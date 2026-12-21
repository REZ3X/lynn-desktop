import { invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';
import { cursorPosition, getCurrentWindow, PhysicalPosition } from '@tauri-apps/api/window';
import { useEffect, useRef, useState } from 'react';
import type { PointerEvent } from 'react';
import { advancePlacement, advanceThrow, avoidOverflow, canGlance, chooseTarget, contain, edgeTarget,
  escapeVelocity, glanceThresholdMs, holdReaction, nearbyGaze, recoverPlacement, summonTarget } from './movement.ts';
import type { DesktopGeometry, Gesture, Placement, Point, Rect } from './movement.ts';

export const idlePose: Placement = { x: 0, y: 0, facing: 1, pose: 'idle' };
type CompanionPreferences = { paused: boolean; quiet: boolean };

type Grab = {
  id: number;
  element: HTMLButtonElement;
  grip: Point;
  initial: Promise<{ cursor: Point; position: Point }>;
  last: { cursor: Point; time: number } | null;
  velocity: Point;
  lastMotion: number;
  started: number;
  screenStart: Point;
  moved: boolean;
  released: boolean;
  canceled: boolean;
};

export function useOverlayMovement(chatEnabled: boolean) {
  const [motion, setMotion] = useState(idlePose);
  const [grabbing, setGrabbing] = useState(false);
  const [visible, setVisible] = useState(false);
  const [glance, setGlance] = useState<Gesture | null>(null);
  const grab = useRef<Grab | null>(null);
  const suppressClick = useRef(false);
  const commentsEnabled = useRef(chatEnabled);
  useEffect(() => { commentsEnabled.current = chatEnabled; }, [chatEnabled]);

  useEffect(() => {
    const overlay = getCurrentWindow();
    const reduced = matchMedia('(prefers-reduced-motion: reduce)');
    let running = true;
    let geometry: DesktopGeometry | null = null;
    let placement: Placement | null = null;
    let shown = false;
    let workArea: Rect | null = null;
    let size = { width: 180, height: 228 };
    let velocity: Point | null = null;
    let restUntil = 0;
    let perchIndex = 0;
    let requestedSpotAt: number | null = null;
    let summonAt: number | null = null;
    let summon: { cursor: Point; area: Rect } | null = null;
    let target: Parameters<typeof advancePlacement>[1] | null = null;
    let edgeApproach: 1 | -1 | null = null;
    let groundTrips = 0;
    let foregroundKey: string | undefined;
    let landedOn: Rect | null = null;
    let unsupportedAt: number | null = null;
    let dropFromTop: number | undefined;
    let recoverFromLandingAt = 0;
    let pointer: Point | null = null;
    const commentDelay = () => 55000 + Math.random() * 35000;
    let nextCommentAt = performance.now() + commentDelay();
    let commentVariant = 0;
    let preferences: CompanionPreferences = { paused: false, quiet: false };
    let preferencesChanged = false;
    let alreadyGlanced = false;
    let lastFrame = performance.now();
    let nextRead = 0;
    let timeout: ReturnType<typeof setTimeout>;
    const subscription = listen<CompanionPreferences>('companion-preferences', event => {
      preferencesChanged = true;
      preferences = event.payload;
      if (preferences.quiet) setGlance(null);
    });
    const spotSubscription = listen('find-another-spot', () => {
      summonAt = null;
      summon = null;
      perchIndex += 1;
      requestedSpotAt = performance.now() + 9500;
      target = null;
      edgeApproach = null;
      restUntil = 0;
    });
    const summonSubscription = listen('come-here', () => {
      // Let the tray menu close and give the user time to move the pointer.
      summonAt = performance.now() + 1200;
      summon = null;
    });

    const clearGrab = async (current: Grab) => {
      if (grab.current !== current) return;
      grab.current = null;
      setGrabbing(false);
      try {
        if (current.element.hasPointerCapture(current.id)) current.element.releasePointerCapture(current.id);
      } finally {
        await invoke('companion_grip', { grabbed: false });
      }
    };

    const tick = async () => {
      const now = performance.now();
      const currentGrab = grab.current;
      const dt = Math.max(0, (now - lastFrame) / 1000);
      let next = placement;
      try {
        if (now >= nextRead) {
          nextRead = now + (currentGrab ? 55 : 125);
          const visibleNow = await overlay.isVisible();
          if (!running) return;
          if (visibleNow !== shown) {
            shown = visibleNow;
            setVisible(visibleNow);
          }
          if (!shown) {
            velocity = null;
            requestedSpotAt = null;
            summon = null;
            if (summonAt !== null && now > summonAt + 5000) summonAt = null;
            target = null;
            edgeApproach = null;
            setGlance(null);
            nextCommentAt = now + commentDelay();
            if (currentGrab) {
              await currentGrab.initial.catch(() => {});
              await clearGrab(currentGrab);
            }
            return;
          }
          const companionCenter = placement ? {
            x: Math.round(placement.x + size.width / 2), y: Math.round(placement.y + size.height / 2),
          } : null;
          [geometry, size, pointer] = await Promise.all([
            invoke<DesktopGeometry | null>('desktop_geometry', { underCursor: currentGrab !== null, companionCenter,
              scanForLanding: Boolean(currentGrab || velocity || landedOn || unsupportedAt !== null) }),
            overlay.innerSize(),
            preferences.quiet || reduced.matches ? null : cursorPosition().catch(() => null),
          ]);
          if (!placement && geometry) {
            const origin = await overlay.outerPosition();
            placement = { ...idlePose, ...origin };
            restUntil = now + 4000;
            next = placement;
          }
          const foreground = geometry?.foreground;
          const key = foreground ? `${foreground.left}/${foreground.top}/${foreground.right}/${foreground.bottom}` : '';
          if (foregroundKey !== undefined && key !== foregroundKey && !target && !currentGrab && !velocity
            && !landedOn && placement?.pose !== 'hang' && !geometry?.chatOpen) restUntil = now + 550;
          foregroundKey = key;
        }
        if (!running || !shown) return;
        if (summonAt !== null && now >= summonAt && !grab.current) {
          const request = summonAt;
          const [destination, cursor] = await Promise.all([
            invoke<DesktopGeometry | null>('desktop_geometry', { underCursor: true }), cursorPosition(),
          ]);
          if (summonAt === request && !grab.current) {
            summonAt = null;
            if (destination) {
              summon = { cursor, area: destination.workArea };
              velocity = null;
              landedOn = null;
              unsupportedAt = null;
              dropFromTop = undefined;
              requestedSpotAt = null;
              target = null;
              edgeApproach = null;
            }
          }
        }
        const roamingPaused = preferences.paused || preferences.quiet || geometry?.chatOpen;
        const area = geometry && (geometry.companionArea ?? geometry.workArea);
        const safeArea = area && placement ? avoidOverflow(placement, area, size, geometry?.overflow) : area;
        const flightArea = safeArea ?? workArea;
        if (target && safeArea) {
          const bounded = contain(target, safeArea, size);
          if (bounded.x !== target.x || bounded.y !== target.y) {
            target = null;
            edgeApproach = null;
          }
        }
        const recovery = !currentGrab && safeArea && placement
          ? recoverPlacement(placement, safeArea, size) : placement;
        const ledge = landedOn;

        if (currentGrab && geometry) {
          velocity = null;
          requestedSpotAt = null;
          summonAt = null;
          summon = null;
          target = null;
          edgeApproach = null;
          const { cursor: anchor, position } = await currentGrab.initial;
          const cursor = await cursorPosition();
          const dx = cursor.x - anchor.x;
          const dy = cursor.y - anchor.y;
          currentGrab.moved ||= Math.hypot(dx, dy) > 5
            || (!currentGrab.released && now - currentGrab.started >= 175);
          const reaction = holdReaction(now - currentGrab.started, reduced.matches);
          if (currentGrab.moved) {
            landedOn = null;
            unsupportedAt = null;
            dropFromTop = undefined;
            suppressClick.current = true;
            const wanted = { x: position.x + dx, y: position.y + dy };
            workArea = avoidOverflow(wanted, geometry.workArea, size, geometry.overflow);
            const point = contain(wanted, workArea, size);
            next = { ...point, pose: reduced.matches ? 'idle' : 'held', stride: placement?.stride,
              facing: dx < -5 ? -1 : dx > 5 ? 1 : (placement?.facing ?? 1),
              grip: reduced.matches ? undefined : currentGrab.grip,
              squirm: reaction.squirm,
              pull: Math.max(-1, Math.min(1, -currentGrab.velocity.x / (size.width * 4))) };
            const last = currentGrab.last;
            if (last) {
              const elapsed = Math.max(0.012, (now - last.time) / 1000);
              const vx = (cursor.x - last.cursor.x) / elapsed;
              const vy = (cursor.y - last.cursor.y) / elapsed;
              if (vx !== 0 || vy !== 0) {
                currentGrab.lastMotion = now;
                currentGrab.velocity = {
                  x: Math.max(-1800, Math.min(1800, vx * 0.6 + currentGrab.velocity.x * 0.4)),
                  y: Math.max(-1400, Math.min(1400, vy * 0.6 + currentGrab.velocity.y * 0.4)),
                };
              }
            }
          }
          currentGrab.last = { cursor, time: now };
          const escaped = currentGrab.moved && !currentGrab.released && reaction.escape;
          if (escaped && next && workArea) {
            suppressClick.current = true;
            velocity = escapeVelocity(next, workArea, size, currentGrab.grip);
            next = { ...next, pose: reduced.matches ? 'idle' : 'toss', grip: undefined, squirm: undefined, pull: undefined };
            nextRead = 0;
            await clearGrab(currentGrab);
          } else if (currentGrab.released) {
            if (currentGrab.moved) {
              velocity = !currentGrab.canceled && now - currentGrab.lastMotion < 110
                ? currentGrab.velocity : { x: 0, y: 0 };
              if (next) next = { ...next, pose: reduced.matches ? 'idle' : 'toss', grip: undefined, squirm: undefined };
              nextRead = 0;
            }
            await clearGrab(currentGrab);
          }
        } else if (summon && placement && geometry) {
          const center = { x: placement.x + size.width / 2, y: placement.y + size.height / 2 };
          const onDisplay = center.x >= summon.area.left && center.x < summon.area.right
            && center.y >= summon.area.top && center.y < summon.area.bottom;
          const destination = summonTarget(summon.cursor, onDisplay ? area ?? summon.area : summon.area, size, geometry.overflow);
          // A different display can have a gap or another scaling factor.
          // Arrive inside that display directly instead of crossing its boundary.
          next = advancePlacement(placement, destination, size, dt, reduced.matches || !onDisplay);
          if (next.x === destination.x && next.y === destination.y) {
            summon = null;
            restUntil = now + 12000;
            nextRead = 0;
          }
        } else if (geometry?.chatOpen && safeArea && placement) {
          const floor = contain({ x: placement.x, y: safeArea.bottom }, safeArea, size);
          const distance = Math.max(1, Math.min(dt, 0.05) * 1280);
          const y = reduced.matches || placement.y >= floor.y ? floor.y : Math.min(floor.y, placement.y + distance);
          next = { x: floor.x, y, facing: placement.facing, pose: y < floor.y ? 'toss' : 'idle' };
          if (placement.pose !== 'idle' || y !== placement.y) restUntil = now + 1200;
          velocity = null;
          landedOn = null;
          unsupportedAt = null;
          dropFromTop = undefined;
          target = null;
          edgeApproach = null;
        } else if (recovery !== placement) {
          velocity = null;
          landedOn = null;
          unsupportedAt = null;
          dropFromTop = undefined;
          target = null;
          edgeApproach = null;
          next = recovery;
        } else if (velocity && flightArea && placement) {
          const flight = advanceThrow(placement, velocity, flightArea, size, dt,
            geometry?.landingWindows ?? (geometry?.foreground ? [geometry.foreground] : []),
            area ?? undefined, reduced.matches, dropFromTop);
          next = { ...placement, ...flight.position, pose: flight.pose, facing: flight.facing ?? placement.facing,
            speed: 0, pull: undefined };
          velocity = flight.velocity;
          if (!velocity) {
            dropFromTop = undefined;
            landedOn = flight.ledge ?? null;
            restUntil = now + (flight.pose === 'hang' ? 3100 : 6500);
            recoverFromLandingAt = now + 320;
          }
        } else if (ledge && geometry?.landingWindows && !geometry.landingWindows.some(window =>
          window.top === ledge.top && window.left === ledge.left && window.right === ledge.right)) {
          landedOn = null;
          target = null;
          edgeApproach = null;
          dropFromTop = ledge.top;
          unsupportedAt = now + (reduced.matches ? 0 : 135);
          if (placement && !reduced.matches) next = { ...placement, pose: 'startled' };
        } else if (unsupportedAt !== null) {
          if (now >= unsupportedAt) {
            unsupportedAt = null;
            velocity = { x: 0, y: 0 };
          }
        } else if (placement?.pose === 'land' && now >= recoverFromLandingAt) {
          next = { ...placement, pose: 'idle' };
        } else if (placement?.pose === 'hang') {
          if (now >= restUntil) velocity = { x: 0, y: 0 };
        } else if (!currentGrab && geometry && safeArea && (!roamingPaused || requestedSpotAt !== null) && now >= restUntil) {
          const autoTarget = chooseTarget({ ...geometry, workArea: safeArea }, size, requestedSpotAt ?? now, perchIndex);
          if (!target) {
            const onFloor = placement && placement.y >= safeArea.bottom - size.height - 2;
            if (onFloor && !autoTarget.perch && !reduced.matches && requestedSpotAt === null
              && !geometry.overflow && groundTrips++ % 2 === 0) {
              const center = (safeArea.left + safeArea.right) / 2;
              const nearerRight = (placement?.x ?? center) + size.width / 2 >= center;
              const goToNearerEdge = groundTrips % 4 === 1;
              edgeApproach = nearerRight === goToNearerEdge ? 1 : -1;
              target = edgeTarget(safeArea, size, edgeApproach, false);
            } else target = autoTarget;
          } else if (!edgeApproach && !target.edge && (target.perch || autoTarget.perch)) {
            target = autoTarget;
          }
          const destination = target;
          next = advancePlacement(placement, destination, size, dt, reduced.matches);
          if (next.pose !== 'idle' && next.pose !== 'perch') landedOn = null;
          if (next.x === destination.x && next.y === destination.y) {
            if (edgeApproach) {
              target = edgeTarget(safeArea, size, edgeApproach, true);
              edgeApproach = null;
            } else {
              target = null;
              requestedSpotAt = null;
              if (next.pose === 'perch') {
                perchIndex += 1;
                landedOn = geometry.foreground;
              } else landedOn = null;
              restUntil = now + (next.pose === 'hang' ? 2400 : next.pose === 'perch' ? 20000 : 7000);
            }
          }
        } else if (roamingPaused && (placement?.pose === 'walk' || placement?.pose === 'climb' || placement?.pose === 'rope')) {
          next = { ...placement, pose: 'idle', speed: 0 };
        }

        if (!running || !next) return;
        if (!commentsEnabled.current && now >= nextCommentAt) nextCommentAt = now + commentDelay();
        else if (commentsEnabled.current && now >= nextCommentAt && !currentGrab && !preferences.quiet && !geometry?.chatOpen && !geometry?.overflow
          && (next.pose === 'idle' || next.pose === 'perch')) {
          nextCommentAt = now + commentDelay();
          commentVariant = 1 - commentVariant;
          void invoke('make_desktop_comment', { ledge: landedOn, variant: commentVariant }).catch(console.error);
        }
        const idleMs = geometry?.idleMs ?? 0;
        if (idleMs < glanceThresholdMs) alreadyGlanced = false;
        if (!currentGrab && !alreadyGlanced && canGlance(idleMs, next.pose, Boolean(roamingPaused), reduced.matches)) {
          alreadyGlanced = true;
          setGlance({ kind: 'glance', at: now });
        }
        const x = Math.round(next.x);
        const y = Math.round(next.y);
        const gaze = pointer && !preferences.quiet && !reduced.matches && (next.pose === 'idle' || next.pose === 'perch')
          ? nearbyGaze(pointer, next, size) : undefined;
        const gazeChanged = Math.abs((placement?.gaze?.x ?? 0) - (gaze?.x ?? 0)) > 0.015
          || Math.abs((placement?.gaze?.y ?? 0) - (gaze?.y ?? 0)) > 0.015;
        if (gazeChanged || (next !== placement && next.gaze !== placement?.gaze)) {
          next = { ...next, gaze: gazeChanged ? gaze : placement?.gaze };
        }
        if (!placement || Math.round(placement.x) !== x || Math.round(placement.y) !== y) {
          await overlay.setPosition(new PhysicalPosition(x, y));
        }
        if (running && next !== placement && (!placement || placement.pose !== next.pose
          || placement.facing !== next.facing || placement.stride !== next.stride
          || placement.descending !== next.descending || placement.pull !== next.pull
          || placement.grip !== next.grip || placement.squirm !== next.squirm || gazeChanged)) setMotion(next);
        placement = next;
      } catch (error) {
        console.error('Could not position Lynn', error);
        if (currentGrab && grab.current === currentGrab) {
          void clearGrab(currentGrab).catch(console.error);
        }
        nextRead = now + 1000;
      } finally {
        lastFrame = now;
        if (running) timeout = setTimeout(tick, !shown ? 125 : grab.current || velocity
          || placement?.pose === 'walk' || placement?.pose === 'climb' || placement?.pose === 'rope' ? 16 : 34);
      }
    };
    void subscription.then(() => invoke<CompanionPreferences>('overlay_preferences'))
      .then(saved => { if (!preferencesChanged) preferences = saved; })
      .catch(console.error)
      .finally(() => { if (running) void tick(); });
    return () => {
      running = false;
      clearTimeout(timeout);
      void subscription.then(stop => stop()).catch(console.error);
      void spotSubscription.then(stop => stop()).catch(console.error);
      void summonSubscription.then(stop => stop()).catch(console.error);
      if (grab.current) void invoke('companion_grip', { grabbed: false }).catch(console.error);
    };
  }, []);

  function onPointerDown(event: PointerEvent<HTMLButtonElement>) {
    if (event.button !== 0 || grab.current) return;
    const overlay = getCurrentWindow();
    const bounds = event.currentTarget.getBoundingClientRect();
    const grip = { x: (event.clientX - bounds.left) / bounds.width, y: (event.clientY - bounds.top) / bounds.height };
    suppressClick.current = false;
    event.currentTarget.setPointerCapture(event.pointerId);
    setGrabbing(true);
    const initial = Promise.all([
      cursorPosition(), overlay.outerPosition(), invoke('companion_grip', { grabbed: true }),
    ]).then(([cursor, position]) => ({ cursor, position }));
    void initial.catch(() => {}); // The movement loop owns reporting and recovery.
    grab.current = {
      id: event.pointerId, element: event.currentTarget, grip, initial, last: null, velocity: { x: 0, y: 0 }, lastMotion: 0, started: performance.now(),
      screenStart: { x: event.screenX, y: event.screenY },
      released: false, canceled: false, moved: false,
    };
  }

  function onPointerMove(event: PointerEvent<HTMLButtonElement>) {
    const current = grab.current;
    if (current?.id === event.pointerId && Math.hypot(event.screenX - current.screenStart.x,
      event.screenY - current.screenStart.y) > 4) suppressClick.current = true;
  }

  function release(event: PointerEvent<HTMLButtonElement>, canceled = false) {
    const current = grab.current;
    if (!current || current.id !== event.pointerId || current.released) return false;
    onPointerMove(event);
    current.released = true;
    current.canceled = canceled;
    return !canceled && !current.moved && !suppressClick.current;
  }

  return { motion, visible, grabbing, glance, onPointerDown, onPointerMove, release, suppressClick };
}
