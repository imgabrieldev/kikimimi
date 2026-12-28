// What is recorded from a connection is measured in the simulated call.
import assert from "node:assert/strict";
import { it } from "node:test";
import { Connections } from "../src/call/connections.ts";

it("has a connection that broke until it is closed", () => {
  class Connection extends EventTarget {
    connectionState = "new";
  }
  const window = { RTCPeerConnection: Connection as unknown as typeof RTCPeerConnection };
  const connections = new Connections();
  connections.install(window);
  const states = (state: string, one: { connectionState: string }) => {
    one.connectionState = state;
    // Whoever asks first finds the closed ones.
    return [connections.any(), connections.connected()];
  };
  assert.deepEqual([connections.any(), connections.connected()], [false, false]);
  const one = new window.RTCPeerConnection() as unknown as Connection;
  assert.ok(one instanceof Connection);
  assert.deepEqual(states("connected", one), [true, true]);
  assert.deepEqual(states("failed", one), [true, false]);
  assert.deepEqual(states("connecting", one), [true, true]);
  assert.deepEqual(states("closed", one), [false, false]);
});

it("leaves a page alone whose engine makes no calls", () => {
  const window = {};
  new Connections().install(window);
  assert.deepEqual(Object.keys(window), []);
});
