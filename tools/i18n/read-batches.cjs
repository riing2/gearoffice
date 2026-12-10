// SPDX-License-Identifier: AGPL-3.0-only
const fs = require('node:fs');
const path = require('node:path');
const [start, end] = process.argv.slice(2).map(Number);
if (!Number.isInteger(start) || !Number.isInteger(end) || start < 0 || end < start || end > 1000) throw new Error('Invalid batch interval');
const tasks = [];
for (let i = start; i < end; i++) tasks.push(JSON.parse(fs.readFileSync(path.join(__dirname, '../../target/vi-localization', `task-${i}.json`), 'utf8')));
process.stdout.write(JSON.stringify(tasks));
