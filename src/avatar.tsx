import { useEffect, useRef, useState } from 'react';
import { Box3, Color, DirectionalLight, HemisphereLight, MathUtils, OrthographicCamera,
  Scene, Vector3, WebGLRenderer } from 'three';
import { GLTFLoader } from 'three/addons/loaders/GLTFLoader.js';
import { VRMLoaderPlugin, VRMUtils } from '@pixiv/three-vrm';
import type { VRM } from '@pixiv/three-vrm';
import { avatarViewHeight, gestureAmount, stairFoot, walkHeading, walkLegPose } from './movement.ts';
import type { Gesture, Placement, Point } from './movement.ts';

type Motion = Pick<Placement, 'pose' | 'facing' | 'stride' | 'descending' | 'gaze' | 'pull' | 'grip' | 'squirm'>;
type Limb = { upper: number; lower: number };
type WalkRig = { left: Limb; right: Limb; scale: number };

function animate(vrm: VRM, motion: Motion, elapsed: number, poseSeconds: number, delta: number,
  phase: number, walkRig: WalkRig | undefined, reduced: boolean, gesture: Gesture | null, amount: number) {
  const { pose, facing } = motion;
  const lift = gesture?.kind === 'tap' ? amount : 0;
  const tilt = gesture?.kind === 'glance' ? amount : 0;
  const shy = gesture?.kind === 'shy' ? amount : 0;
  const annoyed = gesture?.kind === 'annoyed' ? amount : 0;
  const delighted = gesture?.kind === 'delighted' ? amount : 0;
  const bone = (name: Parameters<typeof vrm.humanoid.getNormalizedBoneNode>[0],
    x: number, z = 0, y = 0, rate = 12) => {
    const node = vrm.humanoid.getNormalizedBoneNode(name);
    if (node) {
      node.rotation.x = rate === Infinity ? x : MathUtils.damp(node.rotation.x, x, rate, delta);
      node.rotation.z = MathUtils.damp(node.rotation.z, z, 12, delta);
      node.rotation.y = MathUtils.damp(node.rotation.y, y, 12, delta);
    }
  };
  const climbing = pose === 'climb' && !reduced;
  const descending = Boolean(motion.descending);
  const startled = pose === 'startled' && !reduced;
  const rope = pose === 'rope' && !reduced;
  const hanging = pose === 'hang';
  const gripping = rope || hanging;
  const stride = Math.sin(phase);
  const step = (pose === 'walk' || climbing || rope) && !reduced ? stride * 0.41 : 0;
  const seated = pose === 'perch';
  const held = pose === 'held' && !reduced;
  const squirm = held ? motion.squirm ?? 0 : 0;
  const wriggle = Math.sin(elapsed * 15) * squirm;
  const tossed = pose === 'toss' && !reduced;
  const impact = pose === 'land' && !reduced
    ? Math.sin(Math.PI * MathUtils.clamp(poseSeconds / 0.32, 0, 1)) : 0;
  const tuck = held ? 0.7 + Math.sin(elapsed * 7) * 0.05 : 0;
  const seat = seated ? (reduced ? 1 : MathUtils.smoothstep(poseSeconds, 0.1, 0.43)) : 0;
  const brace = seated ? (reduced ? 1 : MathUtils.smoothstep(poseSeconds, 0, 0.16)) : 0;
  // The VRM 0 humanoid faces -Z before its outer orientation correction.
  const bend = vrm.meta.metaVersion === '0' ? 1 : -1;
  // The bundled skirt shares the humanoid weights. Keep the two thighs close
  // and use a shallow sit so it can follow the legs without a skirt rig.
  const kneeLift = rope ? 0.74 : 0.27;
  const leftLift = Math.max(0, step / 0.41);
  const rightLift = Math.max(0, -step / 0.41);
  const leg = (swing: number, lift: number, side: 1 | -1) => {
    if (held) return bend * (tuck * (side === 1 ? 1 : 0.64) + wriggle * side * 0.24);
    if (tossed) return bend * (side === 1 ? 0.45 : 0.18);
    if (gripping) return bend * (swing + 0.38 * lift + 0.32);
    return swing + bend * impact * 0.44;
  };
  const knee = (lift: number, side: 1 | -1) => -bend * (held ? tuck * (side === 1 ? 1.16 : 0.94) - wriggle * side * 0.18
    : tossed ? 0.35 : kneeLift * lift + (hanging ? 0.42 : 0) + impact * 0.84);
  let walkDrop = 0;
  const walking = pose === 'walk' && !reduced && walkRig;
  if (walking) {
    const cycle = phase / (2 * Math.PI);
    const left = walkLegPose(cycle, walking.left.upper, walking.left.lower);
    const right = walkLegPose(cycle + 0.5, walking.right.upper, walking.right.lower);
    const rate = poseSeconds < 0.16 ? 24 : Infinity;
    bone('leftUpperLeg', bend * left.hip, 0, 0, rate);
    bone('rightUpperLeg', bend * right.hip, 0, 0, rate);
    bone('leftLowerLeg', bend * left.knee, 0, 0, rate);
    bone('rightLowerLeg', bend * right.knee, 0, 0, rate);
    bone('leftFoot', bend * left.foot, 0, 0, rate);
    bone('rightFoot', bend * right.foot, 0, 0, rate);
    walkDrop = (left.drop + right.drop) / (walking.scale * 2);
  } else if (climbing) {
    const left = stairFoot(phase / (2 * Math.PI), descending);
    const right = stairFoot(phase / (2 * Math.PI) + 0.5, descending);
    bone('leftUpperLeg', bend * left.hip, 0, 0, 20);
    bone('rightUpperLeg', bend * right.hip, 0, 0, 20);
    bone('leftLowerLeg', bend * left.knee, 0, 0, 20);
    bone('rightLowerLeg', bend * right.knee, 0, 0, 20);
    bone('leftFoot', bend * left.foot);
    bone('rightFoot', bend * right.foot);
  } else {
    bone('leftUpperLeg', MathUtils.lerp(leg(step, leftLift, 1), 1.05 * bend, seat));
    bone('rightUpperLeg', MathUtils.lerp(leg(-step, rightLift, -1), 1.05 * bend, seat));
    bone('leftLowerLeg', MathUtils.lerp(knee(leftLift, 1), -1.12 * bend, seat));
    bone('rightLowerLeg', MathUtils.lerp(knee(rightLift, -1), -1.12 * bend, seat));
    bone('leftFoot', bend * (step * 0.36 + impact * 0.23));
    bone('rightFoot', bend * (-step * 0.36 + impact * 0.23));
  }
  if (gripping) {
    const reach = rope ? stride * 0.45 : 0.13;
    bone('leftUpperArm', 0.08 * bend, -0.91 - reach, -1.10 * bend);
    bone('rightUpperArm', 0.08 * bend, 0.94 - reach, 1.10 * bend);
    bone('leftLowerArm', -0.56 + reach * 0.42, 0, -0.18 * bend);
    bone('rightLowerArm', -0.56 - reach * 0.42, 0, 0.18 * bend);
  } else if (startled || climbing) {
    const reach = climbing && !descending ? 0.24 : 0.05;
    const balance = startled ? 0.43 : descending ? 0.65 : 0.96;
    bone('leftUpperArm', bend * (reach - step * 0.45), balance);
    bone('rightUpperArm', bend * (reach + step * 0.45), -balance);
    bone('leftLowerArm', startled ? -0.46 : -0.53);
    bone('rightLowerArm', startled ? -0.46 : -0.53);
  } else {
    bone('leftUpperArm', MathUtils.lerp(held ? (0.38 + 0.28 * wriggle) * bend : tossed ? 0.19 : -step * 0.8, 0.12, brace), MathUtils.lerp(tossed ? 0.72 : held ? 0.95 - 0.22 * wriggle : 1.24 - impact * 0.36, 1.16, brace));
    bone('rightUpperArm', MathUtils.lerp(held ? (0.16 - 0.28 * wriggle) * bend : tossed ? -0.18 : step * 0.8, -0.24, brace), MathUtils.lerp(tossed ? -0.78 : held ? -0.68 - 0.22 * wriggle : -1.24 + impact * 0.36, -1.3, brace));
    bone('leftLowerArm', held ? -0.43 - 0.22 * wriggle : -0.09);
    bone('rightLowerArm', MathUtils.lerp(held ? -0.65 + 0.22 * wriggle : tossed ? -0.35 : -0.09, -0.26, brace));
  }
  const gaze = reduced ? undefined : motion.gaze;
  bone('head', (0.16 * lift - (gaze?.y ?? 0) * 0.21 - impact * 0.12 + 0.14 * squirm
    - (climbing && descending ? 0.25 : 0) - shy * 0.24 - (startled ? 0.37 : 0)) * bend,
    0.19 * tilt + (held ? (motion.pull ?? 0) * -0.13 : 0) - shy * 0.1,
    -0.3 * tilt + (gaze?.x ?? 0) * 0.43 - shy * 0.24);
  bone('chest', gripping ? -0.16 * bend : held ? 0.18 * bend : climbing
    ? bend * (descending ? 0.19 : -0.26) : 0.07 * seat + 0.29 * impact,
  tossed ? -0.18 * facing : reduced ? 0 : Math.sin(elapsed * 2) * 0.018);
  const turn = gripping ? facing * 1.13 : pose === 'walk' || climbing ? facing * (climbing ? 1.05 : walkHeading)
    : seated ? facing * 0.76 : held ? facing * 0.55 : tossed ? facing * 0.42 : 0.12;
  vrm.scene.rotation.y = MathUtils.damp(vrm.scene.rotation.y, turn, 9, delta);
  vrm.scene.rotation.z = MathUtils.damp(vrm.scene.rotation.z,
    held ? 0.21 + (motion.pull ?? 0) * 0.25 + 0.22 * wriggle : gripping ? facing * -0.16 : 0, 10, delta);
  vrm.scene.position.x = MathUtils.damp(vrm.scene.position.x, gripping ? -bend * facing * 0.38 : 0, 12, delta);
  const weightShift = climbing ? (descending ? -0.065 : 0.1) * (0.5 - 0.5 * Math.cos(phase * 2)) : Math.abs(step) * 0.06;
  vrm.scene.position.y = MathUtils.damp(vrm.scene.position.y,
    -0.25 * seat + (walking ? -walkDrop : weightShift)
      + 0.025 * lift + tuck * 0.13 - impact * 0.18, 10, delta);
  vrm.expressionManager?.setValue('angry', Math.max(annoyed * 0.74, squirm * 0.72));
  vrm.expressionManager?.setValue('happy', Math.max(shy * 0.35, delighted * 0.82));
  vrm.expressionManager?.setValue('aa', startled ? 0.48 : 0);
  vrm.update(delta);
}

export function Avatar({ bytes, motion, gesture }: { bytes: ArrayBuffer; motion: Motion; gesture: Gesture | null }) {
  const canvasRef = useRef<HTMLCanvasElement>(null);
  const motionRef = useRef(motion);
  const gestureRef = useRef(gesture);
  const [error, setError] = useState('');
  useEffect(() => { motionRef.current = motion; }, [motion]);
  useEffect(() => { gestureRef.current = gesture; }, [gesture]);

  useEffect(() => {
    const canvas = canvasRef.current;
    if (!canvas) return;
    let renderer: WebGLRenderer;
    try {
      renderer = new WebGLRenderer({ canvas, alpha: true, antialias: true });
    } catch {
      setError('This display cannot start the 3D preview.');
      return;
    }
    setError('');
    const scene = new Scene();
    const viewHalfHeight = avatarViewHeight / 2;
    const camera = new OrthographicCamera(-0.75, 0.75, viewHalfHeight, -viewHalfHeight, 0.01, 100);
    scene.add(new HemisphereLight(new Color('#fffbff'), new Color('#a79acc'), 2.1));
    const key = new DirectionalLight('#ffffff', 2.2);
    key.position.set(1, 2, 3);
    scene.add(key);
    renderer.setPixelRatio(Math.min(window.devicePixelRatio, 2));
    const resize = () => {
      const width = Math.max(canvas.clientWidth, 1);
      const height = Math.max(canvas.clientHeight, 1);
      camera.left = -viewHalfHeight * width / height;
      camera.right = -camera.left;
      camera.updateProjectionMatrix();
      renderer.setSize(width, height, false);
    };
    const observer = new ResizeObserver(resize);
    observer.observe(canvas);
    resize();

    let disposed = false;
    let vrm: VRM | undefined;
    let frame = 0;
    const reduced = matchMedia('(prefers-reduced-motion: reduce)');
    const loader = new GLTFLoader();
    loader.register(parser => new VRMLoaderPlugin(parser));
    void loader.parseAsync(bytes, '').then(gltf => {
      const model = gltf.userData.vrm as VRM | undefined;
      if (!model || disposed) {
        VRMUtils.deepDispose(gltf.scene);
        if (!disposed) setError('Choose a valid VRM avatar.');
        return;
      }
      vrm = model;
      VRMUtils.rotateVRM0(vrm);
      const box = new Box3().setFromObject(vrm.scene);
      const size = box.getSize(new Vector3());
      const center = box.getCenter(new Vector3());
      const rig = new Scene();
      const scale = 1.6 / Math.max(size.y, 0.01);
      rig.scale.setScalar(scale);
      rig.position.set(-center.x * scale, -box.min.y * scale, -center.z * scale);
      // Keep the VRM 0 correction separate from the animated root turn.
      const orientation = new Scene();
      orientation.rotation.y = vrm.scene.rotation.y;
      vrm.scene.rotation.y = 0;
      orientation.add(vrm.scene);
      rig.add(orientation);
      scene.add(rig);
      const measureLeg = (side: 'left' | 'right') => {
        const hip = model.humanoid.getNormalizedBoneNode(`${side}UpperLeg`)?.getWorldPosition(new Vector3());
        const knee = model.humanoid.getNormalizedBoneNode(`${side}LowerLeg`)?.getWorldPosition(new Vector3());
        const foot = model.humanoid.getNormalizedBoneNode(`${side}Foot`)?.getWorldPosition(new Vector3());
        if (!hip || !knee || !foot) return;
        const upper = hip.distanceTo(knee);
        const lower = knee.distanceTo(foot);
        if (upper > 0.01 && lower > 0.01) return { upper, lower };
      };
      const left = measureLeg('left');
      const right = measureLeg('right');
      const walkRig = left && right ? { left, right, scale } : undefined;
      camera.position.set(0, 0.73, 4);
      camera.lookAt(0, 0.73, 0);
      camera.updateMatrixWorld();
      let last = performance.now();
      const start = last;
      let currentPose = motionRef.current.pose;
      let poseStarted = start;
      let phase = motionRef.current.stride ?? 0;
      let distanceDriven = motionRef.current.stride !== undefined;
      let grip: Point | undefined;
      let gripBone: ReturnType<typeof model.humanoid.getNormalizedBoneNode> = null;
      const jointPoint = new Vector3();
      const pointerPoint = new Vector3();
      const renderedPoint = new Vector3();
      const correction = new Vector3();
      const render = (time: number) => {
        if (!vrm) return;
        const motion = motionRef.current;
        if (currentPose !== motion.pose) {
          currentPose = motion.pose;
          poseStarted = time;
        }
        const gesture = gestureRef.current;
        const amount = gestureAmount(gesture, time, reduced.matches);
        const delta = Math.min(0.05, (time - last) / 1000);
        if (motion.stride === undefined) phase += delta * (motion.pose === 'climb' ? 9 : motion.pose === 'rope' ? 7.7 : 10);
        else phase = distanceDriven ? MathUtils.damp(phase, motion.stride, 24, delta) : motion.stride;
        distanceDriven = motion.stride !== undefined;
        const heldAt = motion.pose === 'held' && !reduced.matches ? motion.grip : undefined;
        if (heldAt !== grip) {
          grip = heldAt;
          gripBone = grip ? model.humanoid.getNormalizedBoneNode(grip.y < 0.32 ? 'head' : grip.y < 0.59 ? 'chest' : 'hips') : null;
          if (grip && gripBone) {
            const depth = gripBone.getWorldPosition(renderedPoint).z;
            pointerPoint.set(grip.x * 2 - 1, 1 - grip.y * 2, 0).unproject(camera).setZ(depth);
            gripBone.worldToLocal(jointPoint.copy(pointerPoint));
          }
        }
        animate(vrm, motion, (time - start) / 1000, (time - poseStarted) / 1000,
          delta, phase, walkRig, reduced.matches, gesture, amount);
        if (gripBone) {
          // Move the rendered model in its parent space so the grabbed point
          // stays at the original screen offset while the joints sway.
          gripBone.localToWorld(renderedPoint.copy(jointPoint));
          orientation.worldToLocal(correction.copy(pointerPoint).setZ(renderedPoint.z));
          orientation.worldToLocal(renderedPoint);
          vrm.scene.position.add(correction.sub(renderedPoint));
        }
        last = time;
        renderer.render(scene, camera);
        frame = requestAnimationFrame(render);
      };
      frame = requestAnimationFrame(render);
    }).catch(() => { if (!disposed) setError('Lynn could not load that avatar.'); });

    return () => {
      disposed = true;
      cancelAnimationFrame(frame);
      observer.disconnect();
      if (vrm) VRMUtils.deepDispose(vrm.scene);
      renderer.dispose();
    };
  }, [bytes]);

  return <><canvas className="size-full" ref={canvasRef} aria-label="Lynn's 3D avatar" />
    {error && <p className="avatar-error" role="alert">{error}</p>}</>;
}
