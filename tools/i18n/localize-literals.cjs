// SPDX-License-Identifier: AGPL-3.0-only
// Only programmer-written UI literals are eligible; runtime document strings are never rewritten.
const fs=require('node:fs'),path=require('node:path');
const root=path.resolve(__dirname,'../..');
const known=new Set(JSON.parse(fs.readFileSync(path.join(root,'target/vi-localization/source.json'),'utf8')).rows.map(r=>r.english));
const glossary=JSON.parse(fs.readFileSync(path.join(__dirname,'vi-glossary.json'),'utf8'));
for(const key of Object.keys(glossary)) known.add(key);
const changed=[],unknown=new Map();
function visit(dir,owner){for(const entry of fs.readdirSync(dir,{withFileTypes:true})){
 const full=path.join(dir,entry.name);
 if(entry.isDirectory()){if(!/tests|scenario/.test(entry.name))visit(full,owner);continue;}
 if(!entry.name.endsWith('.rs') || /test|scenario|page_view|sheet_view|flow_layout|export_|slideshow|text_edit|rich_text/.test(entry.name))continue;
 const original=fs.readFileSync(full,'utf8'); let count=0;
 const revised=original.replace(/\.(label|placeholder|tooltip|child)\(\s*("(?:[^"\\]|\\.)*")\s*\)/g,(whole,method,literal)=>{
  let text;try{text=JSON.parse(literal);}catch{return whole;}
  if(!/[A-Za-z]{2}/.test(text) || /^(?:[A-Z][A-Z0-9_.-]*|https?:\/\/\S+)$/.test(text))return whole;
  if(!known.has(text)){if(!unknown.has(text))unknown.set(text,[]);unknown.get(text).push(path.relative(root,full));return whole;}
  count++;const scope=owner==='shell'?'crate::i18n':'crate::shell::i18n';
  return '.'+method+'('+scope+'::text('+literal+'))';
 });
 if(count){changed.push({file:path.relative(root,full),count});if(process.argv.includes('--apply'))fs.writeFileSync(full,revised);}
}}
for(const owner of ['shell','docx','xlsx','pptx'])visit(path.join(root,'crates/ibis-office-'+owner+'/src'),owner);
fs.writeFileSync(path.join(root,'target/vi-localization/literals-audit.json'),JSON.stringify({changed,unknown:[...unknown].map(([text,files])=>({text,files}))},null,2));
console.log(JSON.stringify({files:changed.length,known:changed.reduce((n,r)=>n+r.count,0),unknown:unknown.size}));
