import json, tomllib
from pathlib import Path
from jsonschema import Draft202012Validator
root=Path(__file__).resolve().parent
registry=json.loads((root/'registry.json').read_text())
ids=set(); n=0; negatives=0
for r in registry['skills']:
 p=root/r['path']
 m=tomllib.loads((p/'skill.toml').read_text())
 assert r['id']==m['id'] and m['id'] not in ids
 ids.add(m['id'])
 assert m['binding_status']=='requires_runtime_binding'
 assert (p/'SKILL.md').is_file()
 s=json.loads((p/'schema.json').read_text())
 Draft202012Validator.check_schema(s)
 v=Draft202012Validator(s)
 for x in json.loads((p/'examples.json').read_text()):
  if 'parameters' in x:
   v.validate(x['parameters']); n+=1
   invalid=dict(x['parameters']); invalid['unrecognized_field']='reject this'
   assert not v.is_valid(invalid)
   invalid=dict(x['parameters']); invalid.pop('revision')
   assert not v.is_valid(invalid)
  else: negatives+=1
 checks=json.loads((p/'validation.json').read_text())
 if m['execution']=='native':
  assert m['requires_provider'] is False and checks['expected_provider_calls']==0
for x in ['plan.schema.json','result.schema.json']:
 Draft202012Validator.check_schema(json.loads((root/x).read_text()))
print(f'PASS: {len(ids)} skill manifests, {n} positive parameter examples, {negatives} per-skill routing-only examples; unknown/missing field rejection; top-level schemas. Runtime/GUI/Excel NOT VERIFIED.')
