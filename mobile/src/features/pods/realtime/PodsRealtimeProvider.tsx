import { createContext, useContext, useEffect, useMemo, useRef, type ReactNode } from "react";

import { createDefaultSocket } from "./defaultSocket";
import type { PodsSocket } from "./socket";

type Ctx = {
  socket: PodsSocket;
  /** Ask for the connection; returns a release function. Connects on first lease, closes after the last. */
  acquire: () => () => void;
};

const RealtimeContext = createContext<Ctx | null>(null);

/**
 * Owns the single Pods WebSocket. Chat screens lease it (ref-counted) so no socket
 * stays open while the user is elsewhere in the app; a short grace period avoids
 * reconnect flapping when moving between channels.
 */
export function PodsRealtimeProvider({
  socket: injected,
  idleCloseMs = 5_000,
  children,
}: {
  socket?: PodsSocket;
  idleCloseMs?: number;
  children: ReactNode;
}) {
  const socketRef = useRef<PodsSocket | null>(injected ?? null);
  const leases = useRef(0);
  const idleTimer = useRef<ReturnType<typeof setTimeout> | null>(null);

  const value = useMemo<Ctx>(() => {
    const getSocket = () => (socketRef.current ??= createDefaultSocket());
    return {
      get socket() {
        return getSocket();
      },
      acquire: () => {
        const socket = getSocket();
        leases.current += 1;
        if (idleTimer.current) clearTimeout(idleTimer.current);
        idleTimer.current = null;
        socket.connect();
        let released = false;
        return () => {
          if (released) return;
          released = true;
          leases.current -= 1;
          if (leases.current === 0) {
            idleTimer.current = setTimeout(() => {
              idleTimer.current = null;
              if (leases.current === 0) socket.close();
            }, idleCloseMs);
          }
        };
      },
    };
  }, [idleCloseMs]);

  useEffect(
    () => () => {
      if (idleTimer.current) clearTimeout(idleTimer.current);
      socketRef.current?.close();
    },
    [],
  );

  return <RealtimeContext.Provider value={value}>{children}</RealtimeContext.Provider>;
}

export function usePodsRealtime(): Ctx {
  const ctx = useContext(RealtimeContext);
  if (!ctx) throw new Error("usePodsRealtime must be used inside <PodsRealtimeProvider>");
  return ctx;
}
