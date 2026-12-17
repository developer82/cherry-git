// Previews of images and videos: the web view draws and plays them itself.
import type { MediaContent, MediaSide } from './protocol.ts';

export type Label = (name: string, ...values: string[]) => string;

/** A file's size in the app's language: whole from 10 up, else one decimal. */
export function sizeText(bytes: number, label: Label): string {
  const kilobytes = bytes / 1024;
  const [value, unit] = kilobytes >= 1024 ? [kilobytes / 1024, 'megabytes'] : [kilobytes, 'kilobytes'];
  return label(unit, value >= 10 ? String(Math.round(value)) : String(Math.max(0.1, Math.round(value * 10) / 10)));
}

/** Which version a side is; nothing when it is the only one. */
export function sideText(side: MediaSide, label: Label): string {
  if (side.role === 'only') return '';
  // A side of a conflict may have no name.
  if (side.name === '' && side.role === 'current') return label('keepCurrent');
  if (side.name === '' && side.role === 'incoming') return label('keepIncoming');
  return label(side.role, side.name);
}

export interface MediaView { pause(): void; dispose(): void }

/** Fills `host` with the versions in `content`. */
export function showMedia(host: HTMLElement, content: MediaContent, label: Label): MediaView {
  const urls: string[] = [];
  const videos: HTMLVideoElement[] = [];
  let gone = false;

  const part = (tag: string, className: string, text = ''): HTMLElement => {
    const node = document.createElement(tag);
    node.className = className;
    node.textContent = text;
    return node;
  };

  const show = async (side: MediaSide, frame: HTMLElement, facts: HTMLElement): Promise<void> => {
    const refuse = (): void => { frame.replaceChildren(part('p', 'state', label('noPreview'))); };
    const { file } = side;
    const name = [sideText(side, label), content.path].filter((text) => text !== '').join(': ');
    if (!file) return refuse();
    const size = sizeText(file.size, label);
    facts.textContent = size;
    const measured = (width: number, height: number): void => {
      if (width > 0 && height > 0) facts.textContent = `${width} × ${height} · ${size}`;
    };
    // A blob works alike in every web view; not all play a video straight
    // from the app's own scheme.
    const response = await fetch(`/media/${file.id}`);
    if (!response.ok) throw new Error(`media ${file.id}: ${response.status}`);
    const blob = await response.blob();
    if (gone) return;
    const url = URL.createObjectURL(blob);
    urls.push(url);
    if (file.video) {
      const video = document.createElement('video');
      video.controls = true;
      // The file is here already; this also draws the first frame.
      video.preload = 'auto';
      video.playsInline = true;
      video.setAttribute('aria-label', name);
      video.addEventListener('loadedmetadata', () => measured(video.videoWidth, video.videoHeight));
      video.addEventListener('error', refuse);
      video.src = url;
      videos.push(video);
      frame.replaceChildren(video);
      return;
    }
    const image = document.createElement('img');
    image.alt = name;
    image.draggable = false;
    image.addEventListener('load', () => measured(image.naturalWidth, image.naturalHeight));
    image.addEventListener('error', refuse);
    // A click switches between the whole picture and its actual size.
    image.tabIndex = 0;
    image.setAttribute('role', 'button');
    const toggle = (): void => {
      image.setAttribute('aria-pressed', String(image.classList.toggle('actual')));
    };
    image.addEventListener('click', toggle);
    image.addEventListener('keydown', (event) => {
      if (event.key !== 'Enter' && event.key !== ' ') return;
      event.preventDefault();
      toggle();
    });
    image.src = url;
    frame.replaceChildren(image);
  };

  host.dir = label('direction') === 'rtl' ? 'rtl' : 'ltr';
  for (const side of content.sides) {
    const figure = part('figure', 'version');
    const caption = part('figcaption', '');
    const facts = part('span', 'state');
    facts.dir = 'ltr';
    caption.append(part('span', 'name', sideText(side, label)), facts);
    const frame = part('div', 'frame');
    figure.append(caption, frame);
    host.append(figure);
    show(side, frame, facts).catch(() => {
      if (!gone) frame.replaceChildren(part('p', 'state', label('noPreview')));
    });
  }

  const pause = (): void => videos.forEach((video) => video.pause());
  return {
    pause,
    dispose: () => {
      gone = true;
      pause();
      urls.forEach((url) => URL.revokeObjectURL(url));
    },
  };
}
