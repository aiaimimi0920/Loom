import { Select, Switch } from "@neuro/ui";
import { useEffect, useId, useRef, useState } from "react";
import { useUiText } from "../../i18n/index.ts";
import { getJson, putJson } from "../../services/loomApi/transport.ts";
import { pushAppToast } from "../feedback/AppFeedback";

const actions = ["minify", "copy-and-close", "close", "toggle-actual-size", "none"] as const;
type Action = typeof actions[number];
type Policy = { doubleClickAction: Action; forceRedaction: boolean };
type View = {
  online: boolean;
  receiverGeneration: string | null;
  revision: number;
  policy: Policy;
  supportedDoubleClickActions: Action[];
  pendingRequestId: string | null;
  lastReceipt: { requestId: string; status: string; code: string; appliedRevision?: number } | null;
};
type Pending = { id: string; generation: string; deadline: number; revision: number; policy: Policy };

// Neither a legacy response nor a partially decoded report means "off".
function checkedView(view: View): View {
  if (typeof view.online !== "boolean" || typeof view.policy?.forceRedaction !== "boolean" ||
      !actions.includes(view.policy.doubleClickAction) || !Array.isArray(view.supportedDoubleClickActions) ||
      !Number.isSafeInteger(view.revision) || view.revision < 0 ||
      (view.online && (!view.supportedDoubleClickActions.includes(view.policy.doubleClickAction) ||
        typeof view.receiverGeneration !== "string" || !/^[0-9a-f]{32}$/i.test(view.receiverGeneration)))) {
    throw new Error("Invalid Otter pin interaction report");
  }
  return view;
}

function samePolicy(left: Policy, right: Policy) {
  return left.doubleClickAction === right.doubleClickAction && left.forceRedaction === right.forceRedaction;
}

export function OtterPinInteraction({ baseUrl, online, deviceId }: {
  baseUrl: string; online: boolean; deviceId: string | null;
}) {
  const { t } = useUiText();
  const controlId = useId();
  const hintId = `${controlId}-hint`;
  const label = (key: string) => t(`settings.pinInteraction.${key}`);
  const [view, setView] = useState<View | null>(null);
  const [busy, setBusy] = useState(false);
  const [message, setMessage] = useState<"failed" | "expired" | "readFailed" | null>(null);
  const pending = useRef<Pending | null>(null);
  const current = useRef<{ disposed: boolean; writing: boolean; version: number } | null>(null);
  const locale = useRef(label);
  locale.current = label;
  const path = deviceId === null ? null : `/api/v1/otter/devices/${encodeURIComponent(deviceId)}/pin-interaction`;

  useEffect(() => {
    if (!online || !path) return;
    const scope = { disposed: false, writing: false, version: 0 };
    current.current = scope;
    let timer: ReturnType<typeof setTimeout>;
    const poll = async () => {
      const version = scope.version;
      try {
        if (scope.writing) return;
        const snapshot = checkedView(await getJson<View>(baseUrl, path));
        if (scope.disposed || version !== scope.version) return;
        setView(snapshot);
        setMessage((value) => value === "readFailed" ? null : value);
        const requested = pending.current;
        if (!requested) return;
        const receipt = snapshot.lastReceipt;
        if (snapshot.receiverGeneration !== requested.generation ||
            (snapshot.pendingRequestId !== requested.id && receipt?.requestId !== requested.id)) {
          pending.current = null;
          setMessage("failed");
        } else if (receipt?.requestId === requested.id) {
          pending.current = null;
          if (receipt.status === "applied" && receipt.code === "ok" && receipt.appliedRevision === snapshot.revision &&
              snapshot.revision === requested.revision && samePolicy(snapshot.policy, requested.policy)) {
            pushAppToast({ level: "info", text: locale.current("applied") });
          } else {
            setMessage(receipt.status === "expired" ? "expired" : "failed");
          }
        }
      } catch {
        if (!scope.disposed && version === scope.version) {
          setView(null);
          setMessage("readFailed");
          if (pending.current && performance.now() >= pending.current.deadline) {
            pending.current = null;
          }
        }
      } finally {
        if (!scope.disposed) timer = setTimeout(() => void poll(), 900);
      }
    };
    void poll();
    return () => {
      scope.disposed = true;
      clearTimeout(timer);
      current.current = null;
      pending.current = null;
    };
  }, [baseUrl, online, path]);

  const submit = async (policy: Policy) => {
    const scope = current.current;
    if (!scope || !path || !view?.online || !view.receiverGeneration || view.pendingRequestId ||
        pending.current || scope.writing ||
        samePolicy(view.policy, policy) ||
        !view.supportedDoubleClickActions.includes(policy.doubleClickAction)) return;
    const generation = view.receiverGeneration;
    scope.writing = true;
    ++scope.version;
    setBusy(true);
    setMessage(null);
    try {
      const next = checkedView(await putJson<View>(baseUrl, `${path}?receiverGeneration=${encodeURIComponent(generation)}`, {
        expectedRevision: view.revision,
        policy,
      }));
      if (scope.disposed) return;
      if (!next.pendingRequestId || next.receiverGeneration !== generation ||
          next.revision !== view.revision || !samePolicy(next.policy, view.policy)) {
        throw new Error("Missing pin interaction request for the selected receiver");
      }
      pending.current = { id: next.pendingRequestId, generation, deadline: performance.now() + 12_000,
        revision: view.revision + 1, policy };
      setView(next);
    } catch {
      if (!scope.disposed) setMessage("failed");
    } finally {
      scope.writing = false;
      if (!scope.disposed) setBusy(false);
    }
  };

  const waiting = busy || Boolean(view?.pendingRequestId) || (view !== null && pending.current !== null);
  const loading = online && path !== null && view === null && message === null;
  const action = view?.online ? view.policy.doubleClickAction : "";
  const status = waiting ? label("pending")
    : loading ? t("common.loading")
    : !action ? label(deviceId === null ? "selectDevice" : "connect") : null;
  const disabled = !online || !view?.online || waiting;
  return (<>
    <div className="settings-network-row" data-setting-id="otter-pin-interaction" tabIndex={-1}>
      <div className="settings-network-row__label">
        <label htmlFor={controlId}><strong>{label("action")}</strong></label>
        {message ? (
          <small id={hintId} className="n-field-error" role="alert">{label(message)}</small>
        ) : (
          <span id={hintId} role={status ? "status" : undefined}>{status ?? label(`${action}Detail`)}</span>
        )}
      </div>
      <Select
        id={controlId}
        className="settings-network-row__control"
        aria-describedby={hintId}
        value={action}
        disabled={disabled}
        onChange={(event) => {
          const value = actions.find((option) => option === event.target.value);
          if (value && view) void submit({ doubleClickAction: value, forceRedaction: view.policy.forceRedaction });
        }}
      >
        {!action && <option value="" disabled>—</option>}
        {actions.map((value) => (
          <option key={value} value={value} disabled={!view?.supportedDoubleClickActions.includes(value)}>
            {label(value)}
          </option>
        ))}
      </Select>
    </div>
    <div className="settings-network-row" data-setting-id="otter-force-redaction" tabIndex={-1}>
      <div className="settings-network-row__label">
        <strong>{label("forceRedaction")}</strong>
        <span id={`${hintId}-privacy`}>{status ?? label("forceRedactionDetail")}</span>
      </div>
      <Switch
        className="settings-general-toggle"
        aria-label={label("forceRedaction")}
        aria-describedby={message ? hintId : `${hintId}-privacy`}
        checked={view?.online === true && view.policy.forceRedaction}
        disabled={disabled}
        onChange={(event) => {
          if (view) void submit({ doubleClickAction: view.policy.doubleClickAction, forceRedaction: event.target.checked });
        }}
      />
    </div>
  </>);
}
