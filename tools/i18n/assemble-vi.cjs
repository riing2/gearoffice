// SPDX-License-Identifier: AGPL-3.0-only
// Assemble cached translation drafts and reviewed terminology. Final mode rejects missing rows.
const fs = require('node:fs');
const path = require('node:path');
const root = path.resolve(__dirname, '../..');
const work = path.join(root, 'target/vi-localization');
const source = JSON.parse(fs.readFileSync(path.join(work, 'source.json'),'utf8'));
const glossary = JSON.parse(fs.readFileSync(path.join(__dirname,'vi-glossary.json'),'utf8'));
const translated = new Map();
const bad = [];
for(const file of fs.readdirSync(work).filter(f=>/^result-\d+\.json$/.test(f))) {
  const result=JSON.parse(fs.readFileSync(path.join(work,file),'utf8'));
  for(const line of result.text.split(/\r?\n/)) {
    if(!line.trim()) continue;
    const match=line.match(/^\s*ZXROW\s*(\d+)\s*ZX\s*[:：]\s*(.*)$/i);
    if(!match) {
      const marker=line.match(/ZXROW\s*(\d+)\s*ZX/i);
      const record=marker && source.records[Number(marker[1])];
      if(record && glossary[record.english]!==undefined) {translated.set(record.id,glossary[record.english]);continue;}
      bad.push({file,line});continue;
    }
    translated.set(Number(match[1]),match[2].trim());
  }
}
const missing=[], invalid=[], values=new Map();
for(const record of source.records) {
  let value=glossary[record.english] ?? record.fixed ?? translated.get(record.id);
  if(value===undefined || value===null) {missing.push(record.id); value=record.english;}
  for(const [key,original] of record.masks) value=value.replaceAll(key,original);
  if(/ZXPH\d+ZX|ZXROW\d+ZX/.test(value)) invalid.push({id:record.id,reason:'Unresolved token',value});
  const placeholders=s=>[...s.matchAll(/\{[^{}]+\}|\\[nrt]/g)].map(m=>m[0]).sort().join('|');
  if(placeholders(value)!==placeholders(record.english)) invalid.push({id:record.id,reason:'Changed placeholder',english:record.english,value});
  if(/^[A-Z]/.test(record.english) && /^[a-zà-ỹ]/u.test(value)) value=value[0].toLocaleUpperCase('vi')+value.slice(1);
  values.set(record.english,value);
}
const audit={rows:source.rows.length,unique:source.records.length,translated:source.records.length-missing.length,missing,invalid,bad};
fs.writeFileSync(path.join(work,'audit.json'),JSON.stringify(audit,null,2));
if((missing.length || invalid.length || bad.length) && !process.argv.includes('--draft')) {
  console.error(JSON.stringify({missing:missing.length,invalid:invalid.length,bad:bad.length}));process.exit(1);
}
const folder=path.join(root,'crates/ibis-office-base/i18n/vi');fs.mkdirSync(folder,{recursive:true});
fs.writeFileSync(path.join(root,'crates/ibis-office-base/i18n/vi-common.tsv'),
  '# SPDX-License-Identifier: AGPL-3.0-only\n'+Object.entries(glossary).map(([english,value])=>english+'\t'+value).join('\n')+'\n');
for(const file of [...new Set(source.rows.map(r=>r.file))]) {
  const rows=source.rows.filter(r=>r.file===file).map(row=>{
    let value=values.get(row.english);
    if(row.english==='Header' && /table|column|row|csv|query/.test(row.key)) value='Tiêu đề';
    return row.key+'\t'+value;
  });
  fs.writeFileSync(path.join(folder,file),'# SPDX-License-Identifier: AGPL-3.0-only\n'+rows.join('\n')+'\n');
}
console.log(JSON.stringify({rows:audit.rows,translated:audit.translated,missing:missing.length,invalid:invalid.length,bad:bad.length,draft:process.argv.includes('--draft')}));
