/** The call's own connections, kept from the moment Meet makes them. */

export interface Live {
  theirSound: MediaStreamTrack[];
  theirPictures: MediaStreamTrack[];
  mySound: MediaStreamTrack[];
  myPictures: MediaStreamTrack[];
}

export class Connections {
  #open = new Set<RTCPeerConnection>();
  onTrack: () => void = () => {};

  /** Puts itself between the page and `RTCPeerConnection`. It has to run before the page's scripts. */
  install(window: { RTCPeerConnection?: typeof RTCPeerConnection }): void {
    const Original = window.RTCPeerConnection;
    // An engine that makes no calls still shows the day's meetings.
    if (Original === undefined) return;
    const keep = (connection: RTCPeerConnection) => this.#keep(connection);
    // A subclass by `Reflect.construct` and not a wrapper object, so `instanceof` and statics still hold.
    window.RTCPeerConnection = new Proxy(Original, {
      construct(target, args, newTarget) {
        const connection = Reflect.construct(target, args, newTarget) as RTCPeerConnection;
        keep(connection);
        return connection;
      },
    });
  }

  #keep(connection: RTCPeerConnection): void {
    this.#open.add(connection);
    connection.addEventListener("track", (event) => {
      event.track.addEventListener("unmute", () => this.onTrack());
      this.onTrack();
    });
  }

  #alive(): RTCPeerConnection[] {
    // `close()` tells nobody, so the closed ones are found by looking.
    for (const connection of this.#open) if (connection.connectionState === "closed") this.#open.delete(connection);
    return [...this.#open];
  }

  /** Whether there is any, be it one that broke. Whoever leaves a call closes them all. */
  any(): boolean {
    return this.#alive().length > 0;
  }

  connected(): boolean {
    return this.#alive().some((c) => c.connectionState === "connected" || c.connectionState === "connecting");
  }

  live(): Live {
    const connections = this.#alive();
    const theirs = connections.flatMap((c) => c.getReceivers().map((r) => r.track));
    const mine = connections.flatMap((c) => c.getSenders().map((s) => s.track));
    const of = (tracks: (MediaStreamTrack | null)[], kind: string) =>
      [...new Set(tracks)].filter((t) => t !== null && t.kind === kind && t.readyState === "live") as MediaStreamTrack[];
    return {
      theirSound: of(theirs, "audio"),
      theirPictures: of(theirs, "video"),
      mySound: of(mine, "audio"),
      myPictures: of(mine, "video"),
    };
  }

  /** How many pictures of a track were decoded so far. `null` for a track that did not come over a connection. */
  async decoded(track: MediaStreamTrack): Promise<number | null> {
    for (const connection of this.#alive()) {
      const receiver = connection.getReceivers().find((r) => r.track === track);
      if (receiver === undefined) continue;
      let frames = 0;
      (await receiver.getStats()).forEach((report: { type: string; framesDecoded?: number }) => {
        if (report.type === "inbound-rtp") frames += report.framesDecoded ?? 0;
      });
      return frames;
    }
    return null;
  }
}
