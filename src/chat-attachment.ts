export type Attachment =
  | { kind: 'image'; data: string }
  | { kind: 'pdf'; data: string; name: string }
  | { kind: 'text'; content: string; name: string }
  | { kind: 'video'; frames: string[]; name: string };

export const attachmentLabels = {
  image: 'Image attached', pdf: 'PDF attached', text: 'Text file attached', video: 'Video frames attached',
} satisfies Record<Attachment['kind'], string>;

export const fileTypes = 'image/png,image/jpeg,image/webp,.png,.jpg,.jpeg,.webp,.pdf,.txt,.md,.srt,.vtt,video/mp4,video/webm,.mp4,.webm';
const mib = 1024 * 1024;

function asDataUrl(file: Blob): Promise<string> {
  return new Promise((resolve, reject) => {
    const reader = new FileReader();
    reader.onload = () => typeof reader.result === 'string' ? resolve(reader.result) : reject(new Error('Could not read the attachment.'));
    reader.onerror = () => reject(new Error('Could not read the attachment.'));
    reader.readAsDataURL(file);
  });
}

function awaitMedia(video: HTMLVideoElement, event: 'loadedmetadata' | 'seeked', action: () => void): Promise<void> {
  return new Promise((resolve, reject) => {
    const cleanup = () => {
      clearTimeout(timeout);
      video.removeEventListener(event, complete);
      video.removeEventListener('error', failure);
    };
    const complete = () => { cleanup(); resolve(); };
    const failure = () => { cleanup(); reject(new Error('Lynn couldn’t read this video. Try an MP4 or WebM clip.')); };
    const timeout = setTimeout(failure, 8000);
    video.addEventListener(event, complete, { once: true });
    video.addEventListener('error', failure, { once: true });
    try { action(); } catch { failure(); }
  });
}

async function videoFrames(file: File): Promise<string[]> {
  const video = document.createElement('video');
  const url = URL.createObjectURL(file);
  video.preload = 'auto';
  video.muted = true;
  try {
    await awaitMedia(video, 'loadedmetadata', () => { video.src = url; });
    if (!Number.isFinite(video.duration) || video.duration <= 0 || video.duration > 90 || !video.videoWidth) {
      throw new Error('Choose a video clip up to 90 seconds.');
    }
    const canvas = document.createElement('canvas');
    const scale = Math.min(1, 640 / Math.max(video.videoWidth, video.videoHeight));
    canvas.width = Math.max(1, Math.round(video.videoWidth * scale));
    canvas.height = Math.max(1, Math.round(video.videoHeight * scale));
    const context = canvas.getContext('2d');
    if (!context) throw new Error('Could not prepare frames for this clip.');
    const positions = video.duration < 0.35 ? [0.5] : [0.12, 0.49, 0.86];
    const frames: string[] = [];
    for (const fraction of positions) {
      await awaitMedia(video, 'seeked', () => { video.currentTime = video.duration * fraction; });
      context.drawImage(video, 0, 0, canvas.width, canvas.height);
      frames.push(canvas.toDataURL('image/jpeg', 0.78));
    }
    return frames;
  } finally {
    video.removeAttribute('src');
    video.load();
    URL.revokeObjectURL(url);
  }
}

export async function readAttachment(file: File): Promise<{ name: string; value: Attachment }> {
  const ext = file.name.split('.').at(-1)?.toLowerCase();
  const name = Array.from(file.name).slice(0, 120).join('');
  const formats: Record<string, string> = { png: 'image/png', jpg: 'image/jpeg', jpeg: 'image/jpeg', webp: 'image/webp' };
  const imageType = (ext && formats[ext]) || (Object.values(formats).includes(file.type) && file.type);
  let value: Attachment;
  if (imageType || ext === 'pdf' || file.type === 'application/pdf') {
    if (file.size > 5 * mib) throw new Error('Choose an image or PDF up to 5 MB.');
    const data = await asDataUrl(new Blob([file], { type: imageType || 'application/pdf' }));
    value = imageType ? { kind: 'image', data } : { kind: 'pdf', data, name };
  } else if (ext && ['txt', 'md', 'srt', 'vtt'].includes(ext)) {
    if (file.size > 64 * 1024) throw new Error('Choose a text or subtitle file up to 64 KB.');
    const content = new TextDecoder('utf-8', { fatal: true }).decode(await file.arrayBuffer());
    value = { kind: 'text', content, name };
  } else if (ext === 'mp4' || ext === 'webm' || ['video/mp4', 'video/webm'].includes(file.type)) {
    if (file.size > 30 * mib) throw new Error('Choose a video clip up to 30 MB.');
    value = { kind: 'video', frames: await videoFrames(file), name };
  } else {
    throw new Error('Choose an image, PDF, text, subtitle file, or MP4/WebM clip.');
  }
  return { name, value };
}

export function attachmentPrompt(attachment: Attachment): string {
  if (attachment.kind === 'image') return 'What do you see in this image?';
  if (attachment.kind === 'video') return 'What do you notice in this clip?';
  return 'What is this file about?';
}
