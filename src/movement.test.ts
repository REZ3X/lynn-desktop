import assert from 'node:assert/strict';
import test from 'node:test';
import { advancePlacement, advanceThrow, avatarViewHeight, avoidOverflow, canGlance, chooseTarget, contain,
  edgeTarget, escapeVelocity, gestureAmount, glanceThresholdMs, holdReaction, nearbyGaze, recoverPlacement, stairFoot, summonTarget, walkHeading, walkLegPose,
  walkStrideRatio } from './movement.ts';

const avatar = { width: 180, height: 228 };
const workArea = { left: -1440, top: 0, right: 0, bottom: 860 };
const foreground = { left: -1200, top: 300, right: -350, bottom: 700 };

test('stairs lift the climbing knee higher and reach down on descent', () => {
  const stance = stairFoot(0.32, false);
  const up = stairFoot(0.74, false);
  const down = stairFoot(0.74, true);
  assert.equal(stance.knee, -0);
  assert.ok(up.knee < -0.8 && up.hip > down.hip);
  assert.ok(up.foot < 0 && down.foot > 0);
});

test('losing a perch can land only on a window below the former ledge', () => {
  const nearby = { left: -1200, right: -350, top: 330, bottom: 380 };
  const lower = { ...nearby, top: 550, bottom: 790 };
  const start = { x: -840, y: 240 };
  const fall = advanceThrow(start, { x: 0, y: 0 }, workArea, avatar, 0.01, [nearby, lower], workArea, true, 380);
  assert.equal(fall.ledge, lower);
  assert.equal(fall.pose, 'land');
});

test('walking keeps a planted ankle at the same desktop point until it lifts', () => {
  const upper = 0.37;
  const lower = 0.39;
  const ankle = (phase: number, facing: 1 | -1) => {
    const leg = walkLegPose(phase, upper, lower);
    const forward = upper * Math.sin(leg.hip) + lower * Math.sin(leg.hip + leg.knee);
    const down = upper * Math.cos(leg.hip) + lower * Math.cos(leg.hip + leg.knee);
    const travel = phase * avatarViewHeight * walkStrideRatio;
    return { x: facing * (travel + forward * Math.sin(walkHeading)), y: down + leg.drop };
  };
  for (const facing of [-1, 1] as const) {
    const contact = ankle(0, facing);
    for (const phase of [0.09, 0.31, 0.51, 0.58]) {
      const planted = ankle(phase, facing);
      assert.ok(Math.abs(planted.x - contact.x) < 1e-8);
      assert.ok(Math.abs(planted.y - contact.y) < 1e-8);
    }
    assert.ok(ankle(0.8, facing).y < contact.y - 0.05);
  }
});

test('wide foreground windows offer distinct interior seats and follow window geometry', () => {
  const current = chooseTarget({ workArea, foreground }, avatar, 0);
  const alternate = chooseTarget({ workArea, foreground }, avatar, 0, 1);
  const moved = chooseTarget({ workArea, foreground: { ...foreground, left: -1250, right: -400 } }, avatar, 0);
  assert.equal(current.perch, true);
  assert.ok(current.x > foreground.left && alternate.x > current.x);
  assert.ok(alternate.x + avatar.width < foreground.right);
  assert.equal(moved.x, current.x - 50);
  const previous = advancePlacement(null, current, avatar, 0, false);
  assert.equal(advancePlacement(previous, moved, avatar, 0.05, false).pose, 'walk');
});

test('Lynn climbs to a higher window in successive bounded steps and settles on the perch', () => {
  const target = chooseTarget({ workArea, foreground }, avatar, 0);
  let placement = advancePlacement(null, chooseTarget({ workArea, foreground: null }, avatar, 0), avatar, 0, false);
  let climbingFrames = 0;
  const start = placement;
  let walkedFirst = false;
  for (let frame = 0; frame < 480 && placement.pose !== 'perch'; frame++) {
    const next = advancePlacement(placement, target, avatar, 1 / 60, false);
    assert.ok(next.y <= placement.y && next.y >= target.y);
    assert.ok(Math.hypot(next.x - placement.x, next.y - placement.y) <= 4);
    if (next.pose === 'walk' && next.y === start.y) walkedFirst = true;
    if (next.pose === 'climb') {
      assert.ok(walkedFirst);
      assert.equal(next.descending, false);
      assert.ok((next.stride ?? 0) > (placement.stride ?? 0));
      climbingFrames++;
    }
    placement = next;
  }
  assert.ok(climbingFrames > 60);
  assert.deepEqual({ x: placement.x, y: placement.y, pose: placement.pose }, { x: target.x, y: target.y, pose: 'perch' });
});

test('a closed or maximized window sends Lynn down to the desktop edge', () => {
  const perch = chooseTarget({ workArea, foreground }, avatar, 0);
  const desktop = chooseTarget({ workArea, foreground: workArea }, avatar, 0);
  assert.deepEqual(desktop, chooseTarget({ workArea, foreground: null }, avatar, 0));
  const previous = advancePlacement(null, perch, avatar, 0, false);
  let next = advancePlacement(previous, desktop, avatar, 0.05, false);
  assert.equal(next.pose, 'climb');
  assert.equal(next.descending, true);
  assert.ok(previous.y < next.y && next.y < desktop.y);
  for (let frame = 0; frame < 360 && next.pose !== 'idle'; frame++) {
    const previousY = next.y;
    next = advancePlacement(next, desktop, avatar, 1 / 60, false);
    assert.ok(next.y >= previousY && next.y <= desktop.y);
  }
  assert.equal(next.pose, 'idle');
  assert.equal(next.y + avatar.height, workArea.bottom);
});

test('an interrupted movement frame preserves the stride phase and position', () => {
  const start = chooseTarget({ workArea, foreground: null }, avatar, 0);
  const target = chooseTarget({ workArea, foreground }, avatar, 0);
  const walking = advancePlacement(advancePlacement(null, start, avatar, 0, false), target, avatar, 0.04, false);
  const stopped = advancePlacement(walking, target, avatar, 0, false);
  assert.equal(stopped.stride, walking.stride);
  assert.equal(stopped.x, walking.x);
  assert.equal(stopped.y, walking.y);
});

test('the expanded Windows tray reserves the covered desktop area without blocking the remaining work area', () => {
  const area = { left: 0, top: 0, right: 1440, bottom: 860 };
  const overflow = { left: 1110, top: 728, right: 1410, bottom: 847 };
  const atTray = { x: 1210, y: 632 };
  const clear = contain(atTray, avoidOverflow(atTray, area, avatar, overflow), avatar);
  assert.deepEqual(clear, { x: 1210, y: 490 });
  assert.equal(avoidOverflow(atTray, area, avatar, { ...overflow, left: 1480, right: 1760 }), area);
  const away = { x: 370, y: 632 };
  assert.deepEqual(contain(away, avoidOverflow(away, area, avatar, overflow), avatar), away);
});

test('drag and throw use the work area on side-mounted and bottom taskbars', () => {
  const area = { left: -1370, top: 30, right: 0, bottom: 825 };
  const limit = { x: area.right - avatar.width, y: area.bottom - avatar.height };
  assert.deepEqual(contain({ x: -1450, y: 950 }, area, avatar), { x: area.left, y: limit.y });
  let state = { position: { x: -400, y: 76 }, velocity: { x: 1600, y: 50 } as { x: number; y: number } | null };
  for (let i = 0; i < 350 && state.velocity; i++) {
    state = advanceThrow(state.position, state.velocity, area, avatar, 1 / 60);
    assert.deepEqual(state.position, contain(state.position, area, avatar));
  }
  assert.equal(state.velocity, null);
  assert.equal(state.position.y, limit.y);
});

test('summoning chooses a floor spot beside the pointer on either display', () => {
  const area = { left: -1440, top: 20, right: 0, bottom: 860 };
  const left = summonTarget({ x: -1300, y: 200 }, area, avatar);
  const right = summonTarget({ x: -140, y: 450 }, area, avatar);
  assert.ok(left.x > -1300 && right.x + avatar.width < -140);
  assert.equal(left.y, area.bottom - avatar.height);
  assert.equal(right.y, left.y);
  assert.equal(left.perch, false);
  const overflow = { left: -500, top: 560, right: -5, bottom: 860 };
  const clear = summonTarget({ x: -75, y: 830 }, area, avatar, overflow);
  assert.ok(clear.x + avatar.width <= overflow.left || clear.y + avatar.height <= overflow.top);
  assert.deepEqual({ x: clear.x, y: clear.y }, contain(clear, area, avatar));
});

test('a long hold builds a squirm before a single escape and lands inside the work area', () => {
  assert.deepEqual(holdReaction(2499, false), { squirm: 0, escape: false });
  assert.deepEqual(holdReaction(3500, false), { squirm: 0.5, escape: false });
  assert.deepEqual(holdReaction(5999, false), { squirm: 1, escape: false });
  assert.deepEqual(holdReaction(6000, false), { squirm: 1, escape: true });
  assert.deepEqual(holdReaction(6000, true), { squirm: 0, escape: true });
  const point = { x: workArea.left, y: 80 };
  let state = { position: point, velocity: escapeVelocity(point, workArea, avatar, { x: 0.8, y: 0.4 }) as { x: number; y: number } | null };
  assert.ok(state.velocity!.x > 0);
  for (let i = 0; i < 350 && state.velocity; i++) {
    state = advanceThrow(state.position, state.velocity, workArea, avatar, 1 / 60);
    assert.deepEqual(state.position, contain(state.position, workArea, avatar));
  }
  assert.equal(state.velocity, null);
  assert.equal(state.position.y, workArea.bottom - avatar.height);
});

test('a gentle drop lands on the first visible window under Lynn, including a background window', () => {
  const upper = { left: -1100, right: -400, top: 400, bottom: 650 };
  const lower = { left: -950, right: -200, top: 560, bottom: 750 };
  const unrelated = { left: -1440, right: -1300, top: 260, bottom: 660 };
  let point = { x: -600, y: 55 };
  let velocity = { x: 0, y: 0 };
  for (let frame = 0; frame < 90; frame++) {
    const next = advanceThrow(point, velocity, workArea, avatar, 1 / 60, [unrelated, upper, lower]);
    point = next.position;
    if (!next.velocity) {
      assert.equal(next.pose, 'land');
      assert.equal(next.ledge, upper);
      assert.equal(point.y + avatar.height * 0.88, upper.top);
      return;
    }
    velocity = next.velocity;
  }
  assert.fail('Lynn should have landed');
});

test('a fast fling can grab a screen edge and a tray-imposed boundary still bounces', () => {
  const start = { x: workArea.left + 5, y: 160 };
  const launch = { x: -1250, y: -75 };
  const catchAtEdge = advanceThrow(start, launch, workArea, avatar, 1 / 30, [], workArea);
  assert.equal(catchAtEdge.pose, 'hang');
  assert.equal(catchAtEdge.facing, -1);
  assert.equal(catchAtEdge.velocity, null);
  const restricted = { ...workArea, left: workArea.left + 5 };
  assert.equal(advanceThrow(start, launch, restricted, avatar, 1 / 30, [], workArea).pose, 'toss');
  const fall = advanceThrow(catchAtEdge.position, { x: 0, y: 0 }, workArea, avatar, 1 / 30);
  assert.ok(fall.position.y > catchAtEdge.position.y);
});

test('Lynn can climb a display edge hand-over-hand even when there are no windows', () => {
  const base = edgeTarget(workArea, avatar, 1, false);
  const top = edgeTarget(workArea, avatar, 1, true);
  let state = advancePlacement(null, base, avatar, 0, false);
  for (let frame = 0; frame < 300; frame++) {
    state = advancePlacement(state, top, avatar, 1 / 60, false);
    assert.equal(state.x, base.x);
    assert.equal(state.facing, 1);
    if (state.pose === 'hang') {
      assert.equal(state.y, top.y);
      return;
    }
    assert.equal(state.pose, 'rope');
  }
  assert.fail('Lynn should reach the edge hang');
});

test('gaze aims at a nearby cursor and returns to center outside its radius', () => {
  const position = { x: -800, y: 310 };
  const atRight = nearbyGaze({ x: -600, y: 440 }, position, avatar);
  assert.ok(atRight.x > 0.5 && atRight.y > 0.5);
  assert.deepEqual(nearbyGaze({ x: 0, y: 440 }, position, avatar), { x: 0, y: 0 });
});

test('roaming moves gradually and reduced motion settles immediately', () => {
  const current = chooseTarget({ workArea, foreground: null }, avatar, 0);
  const next = chooseTarget({ workArea, foreground: null }, avatar, 10000);
  const previous = advancePlacement(null, current, avatar, 0, false);
  const walking = advancePlacement(previous, next, avatar, 0.05, false);
  assert.equal(walking.pose, 'walk');
  assert.ok(next.x < walking.x && walking.x < current.x);
  assert.equal(advancePlacement(previous, next, avatar, 0.05, true).x, next.x);
});

test('a paused perch recovers when its display disappears or scaling changes', () => {
  const perch = advancePlacement(null, chooseTarget({ workArea, foreground }, avatar, 0), avatar, 0, false);
  assert.equal(recoverPlacement(perch, workArea, avatar), perch);
  const remaining = { left: 0, right: 1600, top: 0, bottom: 840 };
  const moved = recoverPlacement(perch, remaining, avatar);
  assert.equal(moved.x, 0);
  assert.equal(moved.pose, 'idle');
  assert.equal(recoverPlacement({ ...moved, y: 600 }, remaining, { width: 270, height: 342 }).y, 498);
});

test('attention cues stop during Quiet, reduced motion or active input', () => {
  assert.equal(canGlance(glanceThresholdMs - 1, 'idle', false, false), false);
  assert.equal(canGlance(glanceThresholdMs, 'perch', false, false), true);
  assert.equal(canGlance(glanceThresholdMs, 'perch', true, false), false);
  assert.equal(canGlance(glanceThresholdMs, 'perch', false, true), false);
  assert.equal(canGlance(glanceThresholdMs, 'held', false, false), false);
  assert.equal(canGlance(glanceThresholdMs + 10000, 'idle', false, false), false);
  const tap = { kind: 'tap', at: 250 } as const;
  assert.equal(gestureAmount(tap, 250, false), 0);
  assert.equal(gestureAmount(tap, 450, false), 1);
  assert.equal(gestureAmount(tap, 810, false), 0);
  assert.equal(gestureAmount(tap, 450, true), 0);
});
