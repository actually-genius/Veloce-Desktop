import { useEffect, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { writeText } from "@tauri-apps/plugin-clipboard-manager";
import { Copy, Trash2 } from "lucide-react";
import { preview } from "./preview";
import type { T } from "./i18n";

/** Only mounted while the hidden log page is open. Logs never enter the vault. */
export function CoreLogs({ level, t }: { level: string; t: T }) {
  const [lines, setLines] = useState<string[]>([]);
  const [message, setMessage] = useState("");
  const [clearing, setClearing] = useState(false);
  const mounted = useRef(false), busy = useRef(false);
  async function read(clear = false) {
    if (busy.current || preview) return;
    busy.current = true;
    if (clear) setClearing(true);
    try {
      const result = await invoke<string[] | null>("core_logs", { clear });
      if (!mounted.current) return;
      if (result !== null) {
        setLines(result);
        setMessage("");
      } else if (clear) {
        setMessage(t("Connection is starting. Try again shortly."));
      }
    } catch {
      if (mounted.current) setMessage(t("Core logs are unavailable."));
    } finally {
      busy.current = false;
      if (mounted.current && clear) setClearing(false);
    }
  }
  useEffect(() => {
    mounted.current = true;
    void read();
    const timer = window.setInterval(() => void read(), 1000);
    return () => { mounted.current = false; window.clearInterval(timer); };
  }, []);
  return <section className="panel core-log-panel">
    <div className="core-log-tools">
      <span>{t("Core log level")}: <b dir="ltr">{level}</b></span>
      <button className="subtle" disabled={!lines.length} onClick={async () => {
        try {
          if (preview) await navigator.clipboard.writeText(lines.join("\n"));
          else await writeText(lines.join("\n"));
          setMessage(t("Copied"));
        } catch { setMessage(t("Copy failed")); }
      }}><Copy size={16}/>{t("Copy")}</button>
      <button className="subtle" disabled={clearing || preview} onClick={() => void read(true)}><Trash2 size={16}/>{t("Clear")}</button>
    </div>
    <p>{t("Log level changes apply on reconnect. Logs may contain destinations and other sensitive information.")}</p>
    {message && <small role="status">{message}</small>}
    <pre className="core-log-output" dir="ltr" tabIndex={0} aria-label={t("Core logs")}>{lines.length
      ? lines.join("\n")
      : preview ? t("Core logs are unavailable in preview.") : t("No core logs yet.")}</pre>
  </section>;
}
