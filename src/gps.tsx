import { useEffect, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { Globe2, MapPin, RefreshCw, X } from "lucide-react";
import { type T } from "./i18n";
import { preview } from "./preview";

type GpsStatus =
  | {
      state: "off" | "disconnected" | "proxy" | "waiting" | "missing" | "error";
    }
  | {
      state: "located";
      latitude: number;
      longitude: number;
      port?: number;
      clients?: number;
      geoClue?: "streaming" | "listening" | "failed";
      browser: "idle" | "starting" | "ready" | "failed" | "unavailable";
    };

const messages = {
  off: "GPS is off",
  disconnected: "Connect in VPN (TUN) mode to start.",
  proxy: "GPS is paused in proxy modes. Select VPN (TUN).",
  waiting: "Waiting for VPN exit coordinates…",
  missing: "The exit lookup returned no valid coordinates.",
  error: "Could not read GPS status.",
  located: "Approximate VPN exit",
};
const geoMessages = {
  streaming: "GeoClue socket connected",
  listening: "Waiting for a GeoClue reader",
  failed: "GeoClue socket unavailable",
};
const browserMessages = {
  idle: "",
  starting: "Waiting for browser confirmation…",
  ready: "Location override confirmed in the temporary browser.",
  failed: "Browser setup failed. The override is unconfirmed.",
  unavailable: "Install Chrome, Chromium or Edge in its standard location.",
};

/** Polling observes the native provider. Leaving Settings never controls its lifetime. */
export function GpsDetails({
  t,
  lang,
  retry,
}: {
  t: T;
  lang: string;
  retry: () => void;
}) {
  const [status, show] = useState<GpsStatus>();
  const [pending, setPending] = useState(false);
  const seq = useRef(0);
  useEffect(() => {
    if (preview) return;
    let valid = true;
    let timer: number;
    const poll = async () => {
      const current = seq.current;
      try {
        const value = await invoke<GpsStatus>("gps_status");
        if (valid && current === seq.current) show(value);
      } catch {
        if (valid && current === seq.current) show({ state: "error" });
      }
      if (valid) timer = window.setTimeout(poll, 900);
    };
    void poll();
    return () => {
      valid = false;
      window.clearTimeout(timer);
    };
  }, []);
  if (preview) return <p>{t("Use desktop build to connect.")}</p>;
  if (!status) return <p aria-live="polite">…</p>;
  if (status.state !== "located")
    return (
      <div role="status">
        <p>{t(messages[status.state])}</p>
        {status.state === "missing" && (
          <button
            className="subtle"
            onClick={() => {
              seq.current++;
              show({ state: "waiting" });
              retry();
            }}
          >
            <RefreshCw size={15} /> {t("Retry exit lookup")}
          </button>
        )}
      </div>
    );

  const running = ["starting", "ready"].includes(status.browser);
  const change = async () => {
    setPending(true);
    seq.current++;
    try {
      show(await invoke<GpsStatus>("gps_browser", { open: !running, lang }));
    } catch {
      show({ state: "error" });
    } finally {
      seq.current++;
      setPending(false);
    }
  };
  return (
    <div className="gpsDetails">
      <div className="gpsFix">
        <MapPin size={16} aria-hidden />
        <span>{t(messages.located)}</span>
        <bdi dir="ltr">
          {status.latitude.toFixed(5)}, {status.longitude.toFixed(5)}
        </bdi>
      </div>
      {status.port ? (
        <p>
          <bdi dir="ltr">NMEA · TCP · 127.0.0.1:{status.port}</bdi>
          {" · "}
          {t("Connected GPS clients")} {status.clients}
        </p>
      ) : (
        <p className="error">{t("The local NMEA stream is unavailable.")}</p>
      )}
      {status.geoClue && <p>{t(geoMessages[status.geoClue])}</p>}
      <p>
        {t(
          "Allow location on trusted sites. This temporary window closes on GPS off, disconnect or server change. Save your work first.",
        )}
      </p>
      <button className="subtle" onClick={change} disabled={pending}>
        {running ? <X size={16} /> : <Globe2 size={16} />}
        {t(running ? "Close GPS browser" : "Open GPS browser")}
      </button>
      <p
        role="status"
        className={status.browser === "ready" ? "gpsConfirmed" : ""}
      >
        {t(browserMessages[status.browser])}
      </p>
    </div>
  );
}
