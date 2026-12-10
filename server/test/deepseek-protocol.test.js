import test from "node:test";
import assert from "node:assert/strict";
import { parseDsmlBlocks, readCompletionStream, buildPromptParts } from "../src/services/ai.service.js";

test("parseDsmlBlocks extracts fullwidth and ASCII DSML tool calls and strips raw DSML", () => {
  const dsml =
    'Đang xử lý... <｜DSML｜function_calls><｜DSML｜invoke name="xlsx_copy_range">' +
    '<｜DSML｜parameter name="sheet" string="true">Sheet1</｜DSML｜parameter>' +
    '<｜DSML｜parameter name="source_range" string="true">E</｜DSML｜parameter>' +
    '<｜DSML｜parameter name="target_range" string="true">H</｜DSML｜parameter>' +
    '<｜DSML｜parameter name="convert_to_text" string="false">true</｜DSML｜parameter>' +
    "</｜DSML｜invoke></｜DSML｜function_calls>";

  const { cleanText, toolCalls } = parseDsmlBlocks(dsml);
  assert.ok(!cleanText.includes("DSML"), `raw DSML leaked: ${cleanText}`);
  assert.equal(toolCalls.length, 1);
  assert.equal(toolCalls[0].function.name, "xlsx_copy_range");
  const args = JSON.parse(toolCalls[0].function.arguments);
  assert.equal(args.sheet, "Sheet1");
  assert.equal(args.source_range, "E");
  assert.equal(args.target_range, "H");
  assert.equal(args.convert_to_text, true);
});

test("readCompletionStream assembles chunked native delta.tool_calls and isolates reasoning_content", async () => {
  const enc = new TextEncoder();
  const chunks = [
    `data: ${JSON.stringify({ choices: [{ delta: { reasoning_content: "private internal thought" } }] })}\n\n`,
    `data: ${JSON.stringify({
      choices: [{ delta: { tool_calls: [{ index: 0, id: "call_abc", type: "function", function: { name: "xlsx_copy_", arguments: '{"sheet":' } }] } }],
    })}\n\n`,
    `data: ${JSON.stringify({
      choices: [{ delta: { tool_calls: [{ index: 0, function: { name: "range", arguments: '"Sheet1","source_range":"E","target_range":"H"}' } }] }, finish_reason: "tool_calls" }],
    })}\n\n`,
    "data: [DONE]\n\n",
  ];
  const body = new ReadableStream({
    start(controller) {
      for (const s of chunks) controller.enqueue(enc.encode(s));
      controller.close();
    },
  });
  const events = [];
  for await (const ev of readCompletionStream(body)) events.push(ev);

  assert.ok(!events.some((e) => e.type === "delta" && e.text.includes("private internal thought")));
  const tcEv = events.find((e) => e.type === "tool_calls");
  assert.ok(tcEv, "expected assembled tool_calls event");
  assert.equal(tcEv.tool_calls.length, 1);
  assert.equal(tcEv.tool_calls[0].id, "call_abc");
  assert.equal(tcEv.tool_calls[0].function.name, "xlsx_copy_range");
  assert.deepEqual(JSON.parse(tcEv.tool_calls[0].function.arguments), {
    sheet: "Sheet1",
    source_range: "E",
    target_range: "H",
  });
});

test("readCompletionStream intercepts DSML split across SSE chunk boundaries without leaking raw tags", async () => {
  const enc = new TextEncoder();
  const chunks = [
    `data: ${JSON.stringify({ choices: [{ delta: { content: "Xin chào <｜DS" } }] })}\n\n`,
    `data: ${JSON.stringify({ choices: [{ delta: { content: 'ML｜function_calls><｜DSML｜invoke name="xlsx_copy_range"><｜DSML｜parameter name="source_range" string="true">E</｜DSML｜parameter></｜DSML｜invoke></｜DSML｜function_calls>' } }] })}\n\n`,
    "data: [DONE]\n\n",
  ];
  const body = new ReadableStream({
    start(controller) {
      for (const s of chunks) controller.enqueue(enc.encode(s));
      controller.close();
    },
  });
  const events = [];
  for await (const ev of readCompletionStream(body)) events.push(ev);

  const allDeltas = events.filter((e) => e.type === "delta").map((e) => e.text).join("");
  assert.ok(!allDeltas.includes("DSML"), `chunked DSML leaked into delta: ${allDeltas}`);
  const tcEv = events.find((e) => e.type === "tool_calls");
  assert.ok(tcEv, "chunked DSML must be parsed into tool_calls");
  assert.equal(tcEv.tool_calls[0].function.name, "xlsx_copy_range");
});

test("buildPromptParts produces concise native tool prompt when tools are supplied", () => {
  const { systemInstruction } = buildPromptParts({
    documentKind: "xlsx",
    prompt: "Copy cột E sang cột H",
    hasNativeTools: true,
  });
  assert.ok(systemInstruction.includes("xlsx_copy_range"));
  assert.ok(systemInstruction.includes("tool_calls"));
});
