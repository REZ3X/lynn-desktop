export type Rect = { left: number; top: number; right: number; bottom: number };
export type DesktopGeometry = { workArea: Rect; foreground: Rect | null; companionArea?: Rect;
  idleMs?: number | null; overflow?: Rect | null; chatOpen?: boolean; landingWindows?: Rect[] };
export type Size = { width: number; height: number };
export type Pose = 'idle' | 'walk' | 'climb' | 'rope' | 'hang' | 'perch' | 'held' | 'toss' | 'land' | 'startled';
export type Placement = { x: number; y: number; pose: Pose; facing: 1 | -1;
  speed?: number; stride?: number; descending?: boolean; gaze?: Point; pull?: number; grip?: Point; squirm?: number };
export type Point = { x: number; y: number };
export type Gesture = { kind: 'tap' | 'glance' | 'shy' | 'annoyed' | 'delighted'; at: number };

export const glanceThresholdMs = 90000;
export const walkStrideRatio = 0.31;
export const walkHeading = 0.88;
export const avatarViewHeight = 1.9;

export function stairFoot(cycle: number, descending: boolean) {
  const phase = cycle - Math.floor(cycle);
  const swing = clamp((phase - 0.53) / 0.47, 0, 1);
  const reach = swing * swing * (3 - 2 * swing);
  const lift = Math.sin(Math.PI * (descending ? swing : swing ** 0.74));
  const stride = phase < 0.53 ? 1 - 2 * phase / 0.53 : 2 * reach - 1;
  return {
    hip: descending ? 0.37 * stride + 0.18 * lift : 0.30 * stride + 0.76 * lift,
    knee: -(descending ? 0.41 : 1.05) * lift,
    foot: (descending ? 0.24 : -0.17) * lift,
  };
}

export function canGlance(idleMs: number, pose: Pose, quiet: boolean, reduced: boolean) {
  return !quiet && !reduced && (pose === 'idle' || pose === 'perch')
    && idleMs >= glanceThresholdMs && idleMs < glanceThresholdMs + 10000;
}

export function gestureAmount(gesture: Gesture | null, time: number, reduced: boolean) {
  if (!gesture || reduced) return 0;
  const duration = gesture.kind === 'tap' ? 540 : 1900;
  const progress = (time - gesture.at) / duration;
  if (progress <= 0 || progress >= 1) return 0;
  const rise = Math.min(progress / 0.22, 1);
  const fall = Math.min((1 - progress) / 0.44, 1);
  const amount = Math.min(rise, fall);
  return amount * amount * (3 - 2 * amount);
}

const clamp = (value: number, min: number, max: number) => Math.max(min, Math.min(value, max));

export function walkLegPose(cycle: number, upper: number, lower: number) {
  const phase = cycle - Math.floor(cycle);
  const contact = 0.58;
  const stride = avatarViewHeight * walkStrideRatio / Math.sin(walkHeading);
  const reach = stride * contact / 2;
  const swing = clamp((phase - contact) / (1 - contact), 0, 1);
  const forward = phase <= contact ? reach - stride * phase
    : reach * (2 * swing * swing * (3 - 2 * swing) - 1);
  const lift = Math.sin(swing * Math.PI) ** 2 * (upper + lower) * 0.13;
  const planted = Math.sqrt(Math.max(((upper + lower) * 0.995) ** 2 - reach ** 2, 0.01));
  const down = planted - lift;
  const distance = Math.hypot(forward, down);
  const hip = Math.atan2(forward, down)
    + Math.acos(clamp((upper ** 2 + distance ** 2 - lower ** 2) / (2 * upper * distance), -1, 1));
  const knee = -Math.acos(clamp((distance ** 2 - upper ** 2 - lower ** 2) / (2 * upper * lower), -1, 1));
  return { hip, knee, foot: -hip - knee, drop: upper + lower - planted };
}

export function contain(position: Point, area: Rect, avatar: Size): Point {
  return {
    x: clamp(position.x, area.left, area.right - avatar.width),
    y: clamp(position.y, area.top, area.bottom - avatar.height),
  };
}

export function recoverPlacement(position: Placement, area: Rect, avatar: Size): Placement {
  const inside = contain(position, area, avatar);
  if (inside.x === position.x && inside.y === position.y) return position;
  return { ...position, ...inside, pose: 'idle', speed: 0 };
}

export function avoidOverflow(position: Point, area: Rect, avatar: Size, overflow?: Rect | null) {
  if (!overflow || overflow.left >= area.right || overflow.right <= area.left
    || overflow.bottom <= area.top || overflow.top >= area.bottom) return area;
  const gap = Math.round(avatar.width / 18);
  const regions = [
    { ...area, right: Math.min(area.right, overflow.left - gap) },
    { ...area, left: Math.max(area.left, overflow.right + gap) },
    { ...area, bottom: Math.min(area.bottom, overflow.top - gap) },
    { ...area, top: Math.max(area.top, overflow.bottom + gap) },
  ].filter(rect => rect.right - rect.left >= avatar.width && rect.bottom - rect.top >= avatar.height);
  let distance = Infinity;
  let suitable = area;
  for (const region of regions) {
    const point = contain(position, region, avatar);
    const adjustment = Math.hypot(point.x - position.x, point.y - position.y);
    if (adjustment < distance) {
      suitable = region;
      distance = adjustment;
    }
  }
  return suitable;
}

export function summonTarget(cursor: Point, area: Rect, avatar: Size, overflow?: Rect | null) {
  const gap = Math.round(avatar.width * 0.12);
  const wanted = {
    x: cursor.x < (area.left + area.right) / 2 ? cursor.x + gap : cursor.x - avatar.width - gap,
    y: area.bottom - avatar.height,
  };
  const safe = avoidOverflow(wanted, area, avatar, overflow);
  return { ...contain({ x: wanted.x, y: safe.bottom - avatar.height }, safe, avatar), perch: false };
}

export function holdReaction(elapsedMs: number, reducedMotion: boolean) {
  return { squirm: reducedMotion ? 0 : clamp((elapsedMs - 2500) / 2000, 0, 1), escape: elapsedMs >= 6000 };
}

export function escapeVelocity(position: Point, area: Rect, avatar: Size, grip: Point): Point {
  const left = position.x - area.left;
  const right = area.right - position.x - avatar.width;
  const preferLeft = grip.x > 0.5;
  const direction = (preferLeft && left >= avatar.width * 0.25) || right < avatar.width * 0.25 ? -1 : 1;
  return { x: direction * avatar.width * 1.45, y: -avatar.height * 0.35 };
}

export function chooseTarget(geometry: DesktopGeometry, avatar: Size, now: number, perchIndex = 0) {
  const { workArea, foreground } = geometry;
  const pad = avatar.width / 10;
  const left = workArea.left + pad;
  const right = workArea.right - avatar.width - pad;
  const perchHeight = Math.round(avatar.height * 0.58);
  const visibleLeft = Math.max(foreground?.left ?? 0, workArea.left);
  const visibleRight = Math.min(foreground?.right ?? 0, workArea.right);
  const width = visibleRight - visibleLeft;
  if (foreground && foreground.top - perchHeight >= workArea.top
    && foreground.top - perchHeight + avatar.height <= workArea.bottom && width >= avatar.width) {
    const seat = [0.34, 0.68, 0.49, 0.23, 0.61][perchIndex % 5];
    return {
      x: clamp(visibleLeft + width * seat - avatar.width / 2,
        Math.max(left, visibleLeft), Math.min(right, visibleRight - avatar.width)),
      y: foreground.top - perchHeight,
      perch: true,
    };
  }
  const lane = Math.floor(now / 9500) % 3;
  return {
    x: clamp(left + Math.max(0, right - left) * [0.71, 0.49, 0.26][lane], left, right),
    y: Math.max(workArea.top, workArea.bottom - avatar.height),
    perch: false,
  };
}

export function nearbyGaze(cursor: Point, position: Point, avatar: Size): Point {
  const radius = avatar.height * 1.25;
  const x = (cursor.x - position.x - avatar.width * 0.5) / radius;
  const y = (cursor.y - position.y - avatar.height * 0.20) / radius;
  const distance = Math.hypot(x, y);
  const weight = 1 - clamp((distance - 0.42) / 0.58, 0, 1);
  return { x: clamp(x * 2.4, -1, 1) * weight, y: clamp(y * 2.4, -1, 1) * weight };
}

export function edgeTarget(area: Rect, avatar: Size, direction: 1 | -1, climbing: boolean): MovementTarget {
  const floor = Math.max(area.top, area.bottom - avatar.height);
  return {
    x: direction === 1 ? Math.max(area.left, area.right - avatar.width) : area.left,
    y: climbing ? Math.max(area.top, floor - avatar.height * 1.05) : floor,
    perch: false,
    ...(climbing ? { edge: direction } : {}),
  };
}

function ledgeLanding(position: Point, wanted: Point, area: Rect, avatar: Size, windows: Rect[], dropFromTop?: number) {
  if (wanted.y <= position.y) return;
  let landing: { point: Point; window: Rect } | undefined;
  for (const [index, window] of windows.entries()) {
    if (dropFromTop !== undefined && window.top <= dropFromTop) continue;
    const y = window.top - avatar.height * 0.88;
    if (y < area.top || y < position.y || y > wanted.y || y > area.bottom - avatar.height) continue;
    if (landing && y >= landing.point.y) continue;
    const progress = (y - position.y) / (wanted.y - position.y);
    const x = contain({ x: position.x + (wanted.x - position.x) * progress, y }, area, avatar).x;
    const center = x + avatar.width / 2;
    const margin = avatar.width * 0.16;
    if (center < window.left + margin || center > window.right - margin) continue;
    if (windows.slice(0, index).some(cover => center >= cover.left && center <= cover.right
      && cover.top <= window.top + 1 && cover.bottom > window.top + 1)) continue;
    landing = { point: { x, y }, window };
  }
  return landing;
}

export function advanceThrow(position: Point, velocity: Point, area: Rect, avatar: Size, seconds: number,
  windows: Rect[] = [], screen?: Rect, reducedMotion = false, dropFromTop?: number): {
    position: Point; velocity: Point | null; pose: 'toss' | 'land' | 'hang';
    facing?: 1 | -1; ledge?: Rect;
  } {
  const dt = clamp(seconds, 0, 0.05);
  const nextVelocity = { x: velocity.x * Math.exp(-3.4 * dt), y: velocity.y + 2200 * dt };
  const wanted = reducedMotion ? { x: position.x, y: area.bottom - avatar.height }
    : { x: position.x + nextVelocity.x * dt, y: position.y + nextVelocity.y * dt };
  const landing = ledgeLanding(position, wanted, area, avatar, windows, dropFromTop);
  if (landing) return { position: landing.point, velocity: null, pose: 'land', ledge: landing.window };
  const next = contain(wanted, area, avatar);
  if (reducedMotion) return { position: next, velocity: null, pose: 'land' };
  const side = next.x === area.left ? -1 : 1;
  const atScreenEdge = screen && (side === -1 ? area.left === screen.left : area.right === screen.right);
  if (next.x !== wanted.x && atScreenEdge && Math.abs(nextVelocity.x) > avatar.width * 2.1
    && next.y < area.bottom - avatar.height * 1.42) {
    return { position: next, velocity: null, pose: 'hang', facing: side };
  }
  if (next.x !== wanted.x) nextVelocity.x *= -0.29;
  if (next.y !== wanted.y) {
    nextVelocity.y *= -0.25;
    if (wanted.y > next.y && Math.abs(nextVelocity.y) < 135) {
      nextVelocity.y = 0;
      nextVelocity.x *= 0.78;
    }
  }
  const landed = next.y >= Math.max(area.top, area.bottom - avatar.height)
    && nextVelocity.y === 0 && Math.abs(nextVelocity.x) < 35;
  return { position: next, velocity: landed ? null : nextVelocity, pose: landed ? 'land' : 'toss' };
}

type MovementTarget = ReturnType<typeof chooseTarget> & { edge?: 1 | -1 };

export function advancePlacement(previous: Placement | null, target: MovementTarget,
  avatar: Size, seconds: number, reducedMotion: boolean): Placement {
  const restingPose = target.edge ? 'hang' : target.perch ? 'perch' : 'idle';
  if (!previous || reducedMotion) {
    return { x: target.x, y: target.y, pose: restingPose, facing: target.edge ?? previous?.facing ?? 1, stride: previous?.stride };
  }
  const dx = target.x - previous.x;
  const dy = target.y - previous.y;
  const distance = Math.hypot(dx, dy);
  const dt = clamp(seconds, 0, 0.05);
  const rising = Math.abs(dy);
  // Walk across the desktop before starting a steep approach to a raised ledge.
  // Ease the vertical component in as the approach closes on the seat.
  const approach = dy < -avatar.height * 0.09
    ? clamp((Math.max(avatar.width * 0.45, rising * 0.43) - Math.abs(dx)) / (avatar.width * 0.27), 0, 1)
    : 1;
  const stepY = dy * approach;
  const routeDistance = Math.hypot(dx, stepY);
  const climbing = rising > 3 && Math.abs(stepY) > 0 && (previous.pose === 'climb'
    || Math.abs(stepY) >= Math.min(avatar.height * 0.09, Math.abs(dx) * 0.25));
  const rope = target.edge !== undefined && (climbing || previous.pose === 'rope');
  const desiredSpeed = avatar.width * (rope ? 0.57 : climbing ? 0.91 : 0.62);
  const brakingSpeed = Math.sqrt(2 * avatar.width * 2.8 * distance);
  const lastSpeed = previous.speed ?? 0;
  const speed = Math.min(desiredSpeed, brakingSpeed, lastSpeed + avatar.width * 2.8 * dt);
  const step = speed * dt;
  if (distance <= Math.max(step, 1)) {
    return { x: target.x, y: target.y, pose: restingPose, facing: target.edge ?? previous.facing, stride: previous.stride };
  }
  return {
    x: previous.x + dx / routeDistance * step,
    y: previous.y + stepY / routeDistance * step,
    pose: rope ? 'rope' : climbing ? 'climb' : 'walk',
    speed,
    stride: (previous.stride ?? 0) + step / (avatar.height * (rope ? 0.33 : climbing ? 0.37 : walkStrideRatio)) * Math.PI * 2,
    descending: climbing && dy > 0,
    facing: target.edge ?? (Math.abs(dx) < 1 ? previous.facing : dx > 0 ? 1 : -1),
  };
}
