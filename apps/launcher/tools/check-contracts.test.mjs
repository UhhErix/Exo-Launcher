import assert from 'node:assert/strict'
import test from 'node:test'
import { anonFields, dispatchArms, eventEmitters, isStub, realHandler } from './host-contract-lib.mjs'
import { renderWireSchema } from './generate-exo-wire.mjs'

test('dispatchArms reads switch labels including multi-label arms', () => {
  const cs = `
    object? result = method switch
    {
      "alpha.get" => GetAlpha(new { a = 1, b = "x,y" }),
      "beta.one" or "beta.two" => await RunBetaAsync(method).ConfigureAwait(false),
      "gamma.stub" => new { ok = true },
      "delta.null" => null,
      _ => throw new InvalidOperationException("unknown")
    };
  `
  const arms = dispatchArms(cs)
  assert.equal(arms.size, 5)
  assert.equal(realHandler(arms.get('alpha.get')), true)
  assert.equal(isStub(arms.get('alpha.get')), false)
  assert.equal(realHandler(arms.get('beta.one')), true)
  assert.equal(realHandler(arms.get('beta.two')), true)
  assert.equal(isStub(arms.get('gamma.stub')), true)
  assert.equal(realHandler(arms.get('delta.null')), false)
})

test('eventEmitters detects inline, helper, and raw event objects', () => {
  const cs = `
    PostEvent("one.changed", new { Id = id, Name = name });
    object MapTwo(int v) => new { Value = v };
    PostEvent("two.changed", MapTwo(3));
    var frame = new { @event = "three.frame", Width = w, Height = h };
    PostSessionEvent(target, "game.detailsUpdated", data);
    PostSessionEvent(reader, "game.achievements", new { Id = id, Total = total });
    OtherMethod(target, "unrelated", data);
  `
  assert.deepEqual(eventEmitters(cs, 'one.changed'), [['id', 'name']])
  assert.deepEqual(eventEmitters(cs, 'two.changed'), [['value']])
  assert.deepEqual(eventEmitters(cs, 'three.frame'), [['width', 'height']])
  assert.deepEqual(eventEmitters(cs, 'game.detailsUpdated'), [null])
  assert.deepEqual(eventEmitters(cs, 'game.achievements'), [['id', 'total']])
  assert.deepEqual(eventEmitters(cs, 'unrelated'), [])
  assert.deepEqual(eventEmitters(cs, 'missing.event'), [])
  assert.deepEqual(anonFields('Foo = 1, bar.Baz'), ['foo', 'baz'])
})

test('renderWireSchema emits deterministic Rust and C# schemas', () => {
  const manifest = JSON.stringify({
    version: 1,
    methods: { 'library.get': 'unknown', 'game.get': 'unknown' },
    events: { 'library.updated': 'unknown' },
  })
  const first = renderWireSchema(manifest)
  const second = renderWireSchema(manifest)
  assert.equal(first.schemaHashHex, second.schemaHashHex)
  assert.equal(first.methodCount, 2)
  assert.equal(first.eventCount, 1)
  assert.match(first.rustSource, /pub const METHOD_ID_GAME_GET: u16 = 1;/)
  assert.match(first.rustSource, /pub const METHOD_ID_LIBRARY_GET: u16 = 2;/)
  assert.match(first.csSource, /internal const ushort MethodGameGet = 1;/)
  assert.match(first.csSource, /internal const ushort EventLibraryUpdated = 1;/)
})
