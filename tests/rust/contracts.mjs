import assert from 'node:assert/strict';

const join = tokens => tokens.map(t => t.text).join('');

function attributesBefore(tokens, pos) {
  let i = pos;
  if (tokens[i - 1]?.text === ')' && tokens[tokens[i - 1].mate - 1]?.text === 'pub') {
    i = tokens[i - 1].mate;
  }
  if (tokens[i - 1]?.text === 'pub') i--;
  const attrs = [];
  while (tokens[i - 1]?.text === ']') {
    const start = tokens[i - 1].mate;
    if (tokens[start - 1]?.text !== '#') break;
    attrs.push(join(tokens.slice(start + 1, i - 1)));
    i = start - 1;
  }
  return attrs;
}

function publicField(parts, label) {
  let i = 0;
  const attrs = [];
  while (parts[i]?.text === '#') {
    const next = parts.findIndex((t, n) => n > i && t.text === ']');
    assert(next > i + 1, 'Malformed field attribute in ' + label);
    attrs.push(join(parts.slice(i + 2, next)));
    i = next + 1;
  }
  if (parts[i]?.text === 'pub') {
    i++;
    if (parts[i]?.text === '(') {
      while (i < parts.length && parts[i].text !== ')') i++;
      i++;
    }
  }
  const field = parts[i]?.text;
  assert(field && parts[i + 1]?.text === ':', 'Unnamed IPC field in ' + label);
  const attr = attrs.filter(a => a.startsWith('serde(')).join(',');
  assert(!/\bflatten\b/.test(attr), 'Explicit handling needed for flattened field ' + label + '.' + field);
  if (/\b(skip|skip_serializing)\b/.test(attr)) return null;
  const rename = attr.match(/\brename="([^"]+)"/)?.[1];
  const key = rename ?? field.replace(/_([a-z\d])/g, (_, c) => c.toUpperCase());
  const type = join(parts.slice(i + 2));
  const nullable = type.startsWith('Option<');
  const core = nullable ? type.slice(7, -1) : type;
  let kind;
  if (core === 'bool') kind = 'boolean';
  else if (/^[ui](8|16|32|64|size)$|^f(32|64)$/.test(core)) kind = 'number';
  else if (core === 'String') kind = 'string';
  else if (core.startsWith('Vec<')) kind = 'array';
  else if (/^(BTreeMap|HashMap)<|^(C|ProfileConfig)$/.test(core)) kind = 'object';
  else assert.fail('Classify ' + label + '.' + field + ' before changing its IPC type to ' + core);
  return { key, kind, nullable };
}

function structFields(tokens, pos, name) {
  const attrs = attributesBefore(tokens, pos);
  assert(attrs.some(a => a.startsWith('serde(') && a.includes('rename_all="camelCase"')),
    'Missing camelCase serde annotation on ' + name);
  let start = pos + 2;
  while (start < tokens.length && !['{', ';'].includes(tokens[start].text)) start++;
  assert.equal(tokens[start]?.text, '{', 'Expected a named DTO ' + name);
  const fields = new Map();
  let begin = start + 1, depth = 0;
  const end = tokens[start].mate;
  for (let i = begin; i <= end; ++i) {
    const t = tokens[i];
    if (t.text === '<') depth++;
    if (t.text === '>') depth--;
    if (t.mate > i) { i = t.mate; continue; }
    if (i === end || (!depth && t.text === ',')) {
      if (i > begin) {
        const entry = publicField(tokens.slice(begin, i), name);
        if (entry) {
          assert(!fields.has(entry.key), 'Duplicate serialized key in ' + name + ': ' + entry.key);
          fields.set(entry.key, entry);
        }
      }
      begin = i + 1;
    }
  }
  if (name === 'Preferences') {
    // Preferences::masked() is the IPC boundary. Check both the removal and
    // its actual serialized result (see the Rust snapshot tests).
    assert(fields.has('apiToken') && join(tokens).includes('obj.remove("apiToken")'),
      'Review Preferences masking before changing the private API token');
    fields.delete('apiToken');
  }
  return fields;
}

export function rustContracts(units, names) {
  const commands = new Map(), registered = new Map(), dtos = new Map();
  for (const { file, tokens } of units.values()) {
    for (let i = 0; i < tokens.length; ++i) {
      if (tokens[i].text === 'struct' && names.has(tokens[i + 1]?.text)) {
        const name = tokens[i + 1].text;
        assert(!dtos.has(name), 'Duplicate Rust DTO: ' + name);
        dtos.set(name, structFields(tokens, i, name));
      }
      if (tokens[i].text === '#' && tokens[i + 1]?.text === '[' &&
          join(tokens.slice(i + 2, i + 5)) === 'tauri::command') {
        let fn = tokens[i + 1].mate + 1;
        while (tokens[fn] && !['fn', '{', ';'].includes(tokens[fn].text)) fn++;
        assert.equal(tokens[fn]?.text, 'fn', file + ': missing command function');
        const name = tokens[fn + 1].text;
        assert(!commands.has(name), 'Duplicate Tauri command: ' + name);
        commands.set(name, file);
      }
      if (file !== 'src/lib.rs' || tokens[i].text !== 'generate_handler') continue;
      assert.equal(join(tokens.slice(i - 2, i + 3)), 'tauri::generate_handler![');
      const entries = join(tokens.slice(i + 3, tokens[i + 2].mate)).split(',').filter(Boolean);
      for (const full of entries) {
        assert(/^(?:\w+::)*\w+$/.test(full), 'Unsupported handler expression: ' + full);
        const name = full.split('::').at(-1);
        assert(!registered.has(name), 'Duplicate registered handler: ' + name);
        registered.set(name, full);
      }
    }
  }
  assert(registered.size, 'Missing handler registry');
  for (const [name, full] of registered) assert(commands.has(name), 'Missing #[tauri::command] on ' + full);
  for (const [name, file] of commands) assert(registered.has(name), file + ': unregistered command ' + name);
  return { registered, dtos };
}
