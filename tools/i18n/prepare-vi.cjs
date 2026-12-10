// SPDX-License-Identifier: AGPL-3.0-only
// Prepare only public UI strings for translation; never read documents or settings.
const fs = require('node:fs');
const path = require('node:path');
const root = path.resolve(__dirname, '../..');
const out = path.join(root, 'target/vi-localization');
fs.mkdirSync(out, { recursive: true });
const files = fs.readdirSync(path.join(root, 'crates/ibis-office-base/i18n/en')).filter(f => f.endsWith('.tsv'));
const rows = files.flatMap(file => fs.readFileSync(path.join(root, 'crates/ibis-office-base/i18n/en', file), 'utf8').split(/\r?\n/).filter(line => line && !line.startsWith('#') && line.includes('\t')).map(line => { const i = line.indexOf('\t'); return { file, key: line.slice(0,i), english: line.slice(i+1) }; }));
const values = [...new Set(rows.map(r => r.english))];
const glossary = JSON.parse(fs.readFileSync(path.join(__dirname, 'vi-glossary.json'), 'utf8'));
const protectedPattern = /\{[^{}]+\}|\\[nrt]|https?:\/\/[^\s]+|[⌘⌃⌥⇧]+(?:[A-Za-z0-9]+|.)|\.(?:docx|xlsx|pptx|pdf|csv|tsv|odt|ods|odp|svg|png|jpg|jpeg|gif|xml|json)\b|\b(?:Microsoft|GearOffice|ibisOffice|PowerPoint|Excel|Windows|OpenAI|ChatGPT|Times New Roman|Calibri|Arial|Segoe UI)\b/g;
let batches = [], batch = [], length = 0;
const records = values.map((english,id) => {
  const fixed = glossary[english];
  const invariant = !/[A-Za-z]/.test(english) || /^[A-Z][A-Z0-9_.]*(?:\(\))?$/.test(english) || english.length === 1 || /^#?[0-9A-Fa-f]{6}$/.test(english);
  const masks = [];
  const masked = english.replace(protectedPattern, value => { const key = `ZXPH${String(masks.length).padStart(4,'0')}ZX`; masks.push([key,value]); return key; });
  const record = { id, english, masks, fixed: fixed === undefined ? (invariant ? english : null) : fixed };
  if (record.fixed === null) {
    const line = `ZXROW${String(id).padStart(5,'0')}ZX: ${masked}`;
    if (length + line.length + 1 > 4200 && batch.length) { batches.push(batch); batch = []; length=0; }
    batch.push({id,line}); length += line.length + 1;
  }
  return record;
});
if(batch.length) batches.push(batch);
fs.writeFileSync(path.join(out,'source.json'), JSON.stringify({rows,records}));
for(let i=0;i<batches.length;i++) fs.writeFileSync(path.join(out,`task-${i}.json`), JSON.stringify({index:i, ids:batches[i].map(x=>x.id), text:batches[i].map(x=>x.line).join('\n')}));
fs.writeFileSync(path.join(out,'manifest.json'), JSON.stringify({rows:rows.length,unique:values.length,batches:batches.length,fixed:records.filter(r=>r.fixed!==null).length}));
console.log(fs.readFileSync(path.join(out,'manifest.json'),'utf8'));
