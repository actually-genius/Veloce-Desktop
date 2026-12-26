import test from "node:test";
import assert from "node:assert/strict";
import { alpnPresets, parseAlpn, headerRows, headerObject, flattenManual, rebuildManual } from "../src/manual-fields.ts";

test("ALPN presets round-trip as ordered arrays and custom entries remain supported", () => {
  for (const preset of alpnPresets) assert.equal(parseAlpn(preset).join(","), preset);
  assert.deepEqual(parseAlpn("h2, http/1.1\nh2, custom"), ["h2", "http/1.1", "custom"]);
  assert.deepEqual(parseAlpn(" , "), []);
});
test("headers preserve custom keys, case and multi-value arrays", () => {
  const obj = { Host: "example.com", "X.Custom-Header": ["one", "two"], "X-Empty": [], "X-Single": [""] };
  assert.deepEqual(headerObject(headerRows(JSON.stringify(obj))), obj);
  assert.deepEqual(headerObject([{name:"", value:"", multiple:false}]), {});
});
test("header editor rejects duplicate names, invalid tokens and CRLF injection", () => {
  assert.throws(() => headerObject(headerRows('{"Host":"a","host":"b"}')));
  assert.throws(() => headerObject([{name:"Bad Name", value:"x", multiple:false}]));
  assert.throws(() => headerObject([{name:"Host", value:"a\r\nX-Evil: x", multiple:false}]));
  assert.throws(() => headerRows('{"Host":42}'));
});
test("manual edit keeps opaque JSON, headers and unknown fields and sets real TLS booleans", () => {
  const schema = { transport:["object"], tls:["object"], server_port:["integer"] };
  const groups = { transport:{headers:["object"]}, tls:{alpn:["array"],insecure:["boolean"]} };
  const original = { type:"vless", server_port:443, tls:{alpn:["h2"], insecure:false, unknown:{enabled:0}}, transport:{headers:{"X.Custom":["a","b"], Host:"x"}}, other:{ "a.b":null, empty:{} } };
  const fields = flattenManual(original, groups);
  assert.deepEqual(JSON.parse(fields["transport.headers"]), original.transport.headers);
  const next = rebuildManual(original, "vless", {...fields, "tls.insecure":"true", "tls.alpn":'["h3","h2"]', "server_port":"8443"}, schema, groups);
  assert.deepEqual(next, {...original, server_port:8443, tls:{...original.tls, insecure:true, alpn:["h3","h2"]}});
  const removed = rebuildManual(original, "vless", {...fields, "transport.headers":""}, schema, groups);
  assert.deepEqual(removed.transport, {});
  assert.throws(() => rebuildManual(original,"vless",{...fields,"transport.headers":"__invalid_headers__"},schema,groups));
});
