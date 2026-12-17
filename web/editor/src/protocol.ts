// Messages between the app and the page. Keep in step with
// crates/infrastructure/src/webview/messages.rs.

export type HunkAction = 'stage' | 'unstage' | 'discard';
export type Choice = 'unresolved' | 'ours' | 'theirs' | 'ours-theirs' | 'theirs-ours';

export interface Doc { key: string; revision: number; path: string; text: string; readOnly: boolean }
export interface Hunk { index: number; line: number }
export interface DiffContent {
  kind: 'diff'; key: string; revision: number; path: string; original: string; modified: string;
  sideBySide: boolean; fullFile: boolean; hunks: Hunk[]; actions: HunkAction[];
  guideColumn: number | null; trailingWhitespace: number[];
}
export interface BlameLine { label: string; row: number | null; age: number; uncommitted: boolean }
export interface Conflict { ours: string; theirs: string; choice: Choice }
export interface ConflictContent {
  kind: 'conflicts'; doc: Doc; conflicts: Conflict[]; oursLabel: string; theirsLabel: string;
  locked: boolean; edited: boolean;
}
// `id` names the file under /media/; a side without a file cannot be shown.
export interface MediaSide {
  role: 'only' | 'before' | 'after' | 'current' | 'incoming'; name: string;
  file: { id: number; video: boolean; size: number } | null;
}
export interface MediaContent { kind: 'media'; key: string; path: string; sides: MediaSide[] }
export type Content =
  | { kind: 'document'; doc: Doc }
  | DiffContent
  | { kind: 'blame'; doc: Doc; lines: BlameLine[] }
  | ConflictContent
  | MediaContent;

export type Command =
  | { type: 'show'; content: Content }
  | { type: 'forget'; key: string }
  | { type: 'marks'; key: string; added: number[]; modified: number[]; deleted: number[] }
  | { type: 'theme'; dark: boolean; colors: Record<string, string>; fontFamily: string; fontSize: number }
  | { type: 'labels'; labels: Record<string, string> }
  | { type: 'edit'; command: 'undo' | 'redo' | 'cut' | 'copy' | 'paste' }
  | { type: 'paste'; text: string }
  | { type: 'focus' }
  | { type: 'pause' }
  | { type: 'sendText'; key: string };

export interface Edit { offset: number; length: number; text: string }
export type Event =
  | { type: 'ready' }
  | { type: 'failed'; message: string }
  | { type: 'edited'; key: string; revision: number; edits: Edit[]; length: number }
  | { type: 'text'; key: string; revision: number; text: string }
  | { type: 'selection'; any: boolean }
  | { type: 'shortcut'; name: string }
  | { type: 'hunk'; revision: number; index: number; action: HunkAction }
  | { type: 'blameRow'; row: number }
  | { type: 'conflict'; index: number; choice: Choice }
  | { type: 'resetConflicts' }
  | { type: 'copy'; text: string }
  | { type: 'pasteRequest' };
