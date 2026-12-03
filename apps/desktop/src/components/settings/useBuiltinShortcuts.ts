// A draft belongs to one exact receiver and revision. Refresh never rebases it implicitly.
import { useCallback, useEffect, useRef, useState } from "react";
import { listManagedDevices } from "../../services/loomApi/otter.ts";
import { postJson } from "../../services/loomApi/transport.ts";
import { observe, parseView, samePolicy, validReceipt, type Policy, type View, type Receipt } from "../../services/loomApi/shortcutPolicy.ts";
import { randomId } from "../../services/randomId.ts";
import { startDisplayPolling } from "../../services/displayPolling.ts";

interface Device { id: string; name: string; view: View }
interface Draft { deviceId: string; generation: string; revision: number; policy: Policy }
interface Tracked extends Draft { requestId: string; until: number; status: Receipt["status"]; code?: string }

export function useBuiltinShortcuts(baseUrl: string, online: boolean) {
  const [devices, setDevices] = useState<Device[]>([]);
  const [selected, select] = useState("");
  const [draft, setDraft] = useState<Draft | null>(null);
  const [tracked, setTracked] = useState<Tracked | null>(null);
  const [loadError, setLoadError] = useState("");
  const [submitError, setSubmitError] = useState("");
  const [loadOK, setLoadOK] = useState(false);
  const epoch = useRef(0);
  const reading = useRef<number | null>(null);
  const submitting = useRef(false);
  const serial = useRef(0);
  const device = devices.find(d => d.id === selected);
  const view = device?.view;

  const refresh = useCallback(async () => {
    const e = epoch.current, s = serial.current;
    if (!online || reading.current === e) return;
    reading.current = e;
    try {
      const result = await listManagedDevices(baseUrl);
      if (e !== epoch.current || s !== serial.current) return;
      const list = result.devices.flatMap(d => {
        const v = d.approval === "approved" && d.enabled !== false && parseView(d.shortcuts);
        return v ? [{ id: d.id, name: d.name, view: v }] : [];
      });
      setDevices(list);
      select(prev => prev || (list.length === 1 ? list[0].id : ""));
      setLoadOK(true);
      setLoadError("");
      setTracked(prev => {
        if (!prev || !["unknown", "pending"].includes(prev.status)) return prev;
        const v = list.find(d => d.id === prev.deviceId)?.view;
        const status = observe(v, prev.generation, prev.revision, prev.policy, prev.requestId,
          performance.now() >= prev.until || prev.status === "unknown");
        return { ...prev, status, code: v?.request?.requestId === prev.requestId ? v.request.code : undefined };
      });
    } catch (cause) {
      if (e === epoch.current && s === serial.current) {
        setLoadOK(false);
        setLoadError(String(cause));
      }
    } finally {
      if (reading.current === e) reading.current = null;
    }
  }, [baseUrl, online]);
  useEffect(() => {
    epoch.current++;
    setLoadOK(false);
    submitting.current = false;
    if (!online) setTracked(p => p?.status === "pending" ? { ...p, status: "unknown" } : p);
    void refresh();
    const stop = online ? startDisplayPolling(() => {
      setTracked(p => p?.status === "pending" && performance.now() >= p.until ? { ...p, status: "unknown" } : p);
      void refresh();
    }, 2000) : undefined;
    return () => { epoch.current++; stop?.(); };
  }, [online, refresh]);
  const applied = tracked?.status === "applied" && tracked.deviceId === selected
    && draft?.revision === tracked.revision && draft.generation === tracked.generation && samePolicy(draft.policy, tracked.policy);
  const working = applied ? null : draft;
  const stale = Boolean(working && (working.deviceId !== selected || working.generation !== view?.receiverGeneration || working.revision !== view?.revision));
  const pending = tracked?.status === "pending";
  const editable = online && loadOK && Boolean(view?.active) && !pending && !stale;
  function edit(policy: Policy) {
    if (!view || !editable || submitting.current) return;
    setSubmitError("");
    setTracked(null);
    setDraft({ deviceId: selected, generation: view.receiverGeneration, revision: view.revision, policy });
  }
  function choose(id: string) {
    if (submitting.current || pending) return;
    select(id); setTracked(null); setDraft(null); setSubmitError("");
  }
  async function send() {
    if (!working || !editable || submitting.current) return;
    const requestId = randomId(), e = epoch.current;
    const r = { ...working, requestId, until: performance.now() + 15_000, status: "pending" as const };
    submitting.current = true;
    serial.current++;
    setTracked(r); setSubmitError("");
    try {
      const ack = await postJson<unknown>(baseUrl, `/v1/devices/${encodeURIComponent(selected)}/shortcut-requests`, {
        requestId, receiverGeneration: working.generation, expectedRevision: working.revision, policy: working.policy,
      });
      if (e !== epoch.current) return;
      if (!validReceipt(ack) || ack.requestId !== requestId) throw Error("shortcut_receipt_invalid");
      // Even an applied retry must have a matching independent devices readback.
      if (ack.status !== "applied") setTracked({ ...r, status: ack.status, code: ack.code });
    } catch (cause) {
      if (e !== epoch.current) return;
      setSubmitError(String(cause));
      setTracked({ ...r, status: "unknown" });
    } finally {
      if (e === epoch.current) { serial.current++; submitting.current = false; void refresh(); }
    }
  }
  return { devices, selected, choose, view, policy: working?.policy ?? view?.policy, edit, send, refresh,
    editable, pending, tracked, error: loadError || (applied ? "" : submitError), stale, dirty: !!working,
    reset: () => { setDraft(null); setTracked(null); setSubmitError(""); } };
}
