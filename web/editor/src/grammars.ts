import type { languages } from 'monaco-editor';

type Grammar = languages.IMonarchLanguage;

const cLikeStrings: languages.IMonarchLanguageRule[] = [
  [/[^\\"]+/, 'string'], [/\\./, 'string.escape'], [/"/, 'string', '@pop'],
];

// Small grammars for languages Monaco has none for (its JSON colors come
// from the JSON language service, which the page leaves out).
export const grammars: Record<string, { grammar: Grammar; config?: languages.LanguageConfiguration }> = {
  json: {
    config: { comments: { lineComment: '//', blockComment: ['/*', '*/'] }, brackets: [['{', '}'], ['[', ']']] },
    grammar: {
      tokenizer: {
        root: [
          [/"(?:[^"\\]|\\.)*"(?=\s*:)/, 'type'],
          [/"/, 'string', '@string'],
          [/-?\d+(?:\.\d+)?(?:[eE][-+]?\d+)?/, 'number'],
          [/\b(?:true|false|null)\b/, 'keyword'],
          [/\/\/.*$/, 'comment'], [/\/\*/, 'comment', '@comment'],
          [/[{}[\]]/, '@brackets'], [/[,:]/, 'delimiter'],
        ],
        string: cLikeStrings,
        comment: [[/[^*]+/, 'comment'], [/\*\//, 'comment', '@pop'], [/\*/, 'comment']],
      },
    },
  },
  toml: {
    config: { comments: { lineComment: '#' }, brackets: [['{', '}'], ['[', ']']] },
    grammar: {
      tokenizer: {
        root: [
          [/^\s*\[\[?[^\]]*\]\]?/, 'type'],
          [/[A-Za-z0-9_-]+(?=\s*[.=])/, 'attribute.name'],
          [/#.*$/, 'comment'],
          [/"""/, 'string', '@multiline'], [/'''/, 'string', '@literalMultiline'],
          [/"/, 'string', '@string'], [/'[^']*'/, 'string'],
          [/\d{4}-\d{2}-\d{2}(?:[T ][\d:.+Z-]+)?/, 'number'],
          [/[-+]?(?:0x[\da-fA-F_]+|0o[0-7_]+|0b[01_]+|[\d_]+(?:\.[\d_]+)?(?:[eE][-+]?\d+)?)/, 'number'],
          [/\b(?:true|false|inf|nan)\b/, 'keyword'],
          [/[{}[\]]/, '@brackets'], [/[=,.]/, 'delimiter'],
        ],
        string: cLikeStrings,
        multiline: [[/"""/, 'string', '@pop'], [/\\./, 'string.escape'], [/[^"\\]+|"/, 'string']],
        literalMultiline: [[/'''/, 'string', '@pop'], [/[^']+|'/, 'string']],
      },
    },
  },
  slint: {
    config: {
      comments: { lineComment: '//', blockComment: ['/*', '*/'] },
      brackets: [['{', '}'], ['[', ']'], ['(', ')']],
    },
    grammar: {
      keywords: [
        'animate', 'as', 'callback', 'changed', 'component', 'else', 'enum', 'export', 'for', 'from', 'function',
        'global', 'if', 'import', 'in', 'in-out', 'inherits', 'out', 'private', 'property', 'public', 'pure',
        'return', 'states', 'struct', 'transitions', 'true', 'false', 'root', 'self', 'parent', 'when', 'let',
      ],
      types: ['bool', 'brush', 'color', 'duration', 'angle', 'float', 'image', 'int', 'length', 'percent', 'string',
        'physical-length', 'relative-font-size', 'easing'],
      tokenizer: {
        root: [
          [/@[\w-]+/, 'annotation'],
          [/#[\da-fA-F]{3,8}\b/, 'number'],
          [/\d+(?:\.\d+)?(?:px|phx|pt|cm|mm|in|rem|ms|s|deg|rad|turn|grad|%)?/, 'number'],
          [/[A-Z][\w-]*/, 'type'],
          [/[a-z_][\w-]*(?=\s*\()/, { cases: { '@keywords': 'keyword', '@default': 'function' } }],
          [/[a-z_][\w-]*/, { cases: { '@keywords': 'keyword', '@types': 'type', '@default': 'identifier' } }],
          [/"/, 'string', '@string'],
          [/\/\/.*$/, 'comment'], [/\/\*/, 'comment', '@comment'],
          [/[{}()[\]]/, '@brackets'], [/<=>|=>|:=|[-+*/=<>!&|?]+/, 'operator'], [/[;:,.]/, 'delimiter'],
        ],
        string: cLikeStrings,
        comment: [[/[^*]+/, 'comment'], [/\*\//, 'comment', '@pop'], [/\*/, 'comment']],
      },
    },
  },
  makefile: {
    config: { comments: { lineComment: '#' } },
    grammar: {
      tokenizer: {
        root: [
          [/#.*$/, 'comment'],
          [/^(?:-?include|ifeq|ifneq|ifdef|ifndef|else|endif|define|endef|export|override)\b/, 'keyword'],
          [/^[\w.%/-]+(?=\s*[:?+]?=)/, 'attribute.name'],
          [/^[^\s:#=][^:#=]*(?=:(?!=))/, 'function'],
          [/\$[({][^)}]*[)}]|\$[@<^?*%]/, 'type'],
          [/"[^"]*"|'[^']*'/, 'string'],
        ],
      },
    },
  },
  diff: {
    grammar: {
      tokenizer: {
        root: [
          [/^(?:diff|index|---|\+\+\+).*$/, 'keyword'], [/^@@.*$/, 'type'],
          [/^\+.*$/, 'string'], [/^-.*$/, 'tag'],
        ],
      },
    },
  },
  po: {
    config: { comments: { lineComment: '#' } },
    grammar: {
      tokenizer: {
        root: [[/^#.*$/, 'comment'], [/^msg\w+(?:\[\d+\])?/, 'keyword'], [/"/, 'string', '@string']],
        string: cLikeStrings,
      },
    },
  },
};
