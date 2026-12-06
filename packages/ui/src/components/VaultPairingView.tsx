import React, { useState } from "react";
import type {
  AlertFanoutResult,
  MaskedSecret,
  PairedDevice,
  PairingInitResponse,
} from "../types";
import { QrMatrix } from "./QrMatrix";

interface VaultPairingViewProps {
  readonly secrets: readonly MaskedSecret[];
  readonly devices: readonly PairedDevice[];
  readonly onSaveSecret: (key: string, value: string) => Promise<void>;
  readonly onDeleteSecret: (key: string) => Promise<void>;
  readonly onGeneratePairingQr: () => Promise<PairingInitResponse>;
  readonly onPairWithCode: (code: string, deviceName: string) => Promise<void>;
  readonly onRevokeDevice: (id: string) => Promise<void>;
  readonly onTestNotifications: () => Promise<readonly AlertFanoutResult[]>;
}

const RECOMMENDED_KEYS = [
  "DEEPSEEK_API_KEY",
  "GEMINI_API_KEY",
  "OLLAMA_BASE_URL",
  "TELEGRAM_BOT_TOKEN",
  "TELEGRAM_CHAT_ID",
  "ALERT_WEBHOOK_URL",
  "SMTP_HOST",
  "SMTP_USERNAME",
  "SMTP_PASSWORD",
  "REPORT_RECIPIENT_EMAIL",
  "GITHUB_TOKEN",
  "LINKEDIN_ACCESS_TOKEN",
  "LINKEDIN_AUTHOR_URN",
  "VPS_SSH_HOST",
  "VPS_SSH_USER",
  "VPS_SSH_PRIVATE_KEY",
];

export function VaultPairingView({
  secrets,
  devices,
  onSaveSecret,
  onDeleteSecret,
  onGeneratePairingQr,
  onPairWithCode,
  onRevokeDevice,
  onTestNotifications,
}: VaultPairingViewProps): React.ReactElement {
  const [secretKey, setSecretKey] = useState<string>(RECOMMENDED_KEYS[0]);
  const [secretVal, setSecretVal] = useState<string>("");
  const [pairing, setPairing] = useState<PairingInitResponse | null>(null);
  const [pairCodeInput, setPairCodeInput] = useState<string>("");
  const [deviceNameInput, setDeviceNameInput] = useState<string>("My Smartphone");
  const [alertResults, setAlertResults] = useState<readonly AlertFanoutResult[] | null>(
    null
  );
  const [testingAlerts, setTestingAlerts] = useState<boolean>(false);

  const handleStoreSecret = async (e: React.FormEvent): Promise<void> => {
    e.preventDefault();
    if (!secretVal.trim()) return;
    await onSaveSecret(secretKey, secretVal.trim());
    setSecretVal("");
  };

  const handleCreateQr = async (): Promise<void> => {
    const res = await onGeneratePairingQr();
    setPairing(res);
  };

  const handleClaimPairing = async (e: React.FormEvent): Promise<void> => {
    e.preventDefault();
    if (!pairCodeInput.trim()) return;
    await onPairWithCode(pairCodeInput.trim(), deviceNameInput.trim() || "Mobile PWA");
    setPairCodeInput("");
  };

  const handleTestPushAlerts = async (): Promise<void> => {
    setTestingAlerts(true);
    try {
      setAlertResults(await onTestNotifications());
    } finally {
      setTestingAlerts(false);
    }
  };

  return (
    <div className="andando-grid-2">
      <section className="andando-card andando-stack">
        <h3>AES-256-GCM Encrypted Secret Vault</h3>
        <p className="andando-subtle">
          Secrets are encrypted at rest with a fresh 96-bit random nonce. Plaintext never
          leaves the Rust engine.
        </p>

        <form className="andando-stack" onSubmit={handleStoreSecret}>
          <label className="andando-field">
            <span>Credential Key</span>
            <select value={secretKey} onChange={(e) => setSecretKey(e.target.value)}>
              {RECOMMENDED_KEYS.map((k) => (
                <option key={k} value={k}>
                  {k}
                </option>
              ))}
            </select>
          </label>
          <label className="andando-field">
            <span>Secret Plaintext Value</span>
            <input
              type="password"
              placeholder="Paste API key, token, or password..."
              value={secretVal}
              onChange={(e) => setSecretVal(e.target.value)}
              required
            />
          </label>
          <button type="submit" className="andando-btn andando-btn-primary">
            Encrypt &amp; Store in Vault
          </button>
        </form>

        <div className="andando-stack">
          {secrets.map((s) => (
            <div key={s.key} className="andando-provider-item">
              <div>
                <strong>{s.key}</strong>
                <div className="andando-subtle">{s.masked_preview}</div>
              </div>
              <button
                type="button"
                className="andando-btn andando-btn-sm andando-btn-danger"
                onClick={() => void onDeleteSecret(s.key)}
              >
                Delete
              </button>
            </div>
          ))}
        </div>
      </section>

      <section className="andando-card andando-stack">
        <h3>Smartphone QR Pairing &amp; Devices</h3>
        <p className="andando-subtle">
          Generate a 5-minute pairing QR on Desktop to issue a revocable device JWT on your
          phone PWA (works over HTTPS or Tailscale).
        </p>

        <button
          type="button"
          className="andando-btn andando-btn-primary"
          onClick={() => void handleCreateQr()}
        >
          Generate Smartphone Pairing QR
        </button>

        {pairing && (
          <div className="andando-qr-box">
            <QrMatrix payload={pairing.qr_payload} />
            <div>
              <div className="andando-subtle">One-Time Code ({pairing.expires_in_seconds}s TTL)</div>
              <code className="andando-pair-code">{pairing.pairing_code}</code>
            </div>
          </div>
        )}

        <form className="andando-stack" onSubmit={handleClaimPairing}>
          <h4>Pair Current Mobile / Browser Session</h4>
          <div className="andando-grid-2">
            <input
              placeholder="One-time pairing code"
              value={pairCodeInput}
              onChange={(e) => setPairCodeInput(e.target.value)}
            />
            <input
              placeholder="Device label (e.g. iPhone)"
              value={deviceNameInput}
              onChange={(e) => setDeviceNameInput(e.target.value)}
            />
          </div>
          <button type="submit" className="andando-btn">
            Exchange Code for Device JWT
          </button>
        </form>

        <div className="andando-stack">
          {devices.map((d) => (
            <div key={d.id} className="andando-provider-item">
              <div>
                <strong>{d.device_name}</strong>
                <div className="andando-subtle">
                  {d.platform} • {d.revoked ? "Revoked" : "Active"}
                </div>
              </div>
              {!d.revoked && (
                <button
                  type="button"
                  className="andando-btn andando-btn-sm andando-btn-danger"
                  onClick={() => void onRevokeDevice(d.id)}
                >
                  Revoke
                </button>
              )}
            </div>
          ))}
        </div>

        <hr />

        <div className="andando-stack">
          <h4>Push Alert Channels Verification</h4>
          <p className="andando-subtle">
            Store <code>TELEGRAM_BOT_TOKEN</code> + <code>TELEGRAM_CHAT_ID</code>,{" "}
            <code>ALERT_WEBHOOK_URL</code>, or SMTP credentials in the Vault, then test delivery.
          </p>
          <button
            type="button"
            className="andando-btn"
            disabled={testingAlerts}
            onClick={() => void handleTestPushAlerts()}
          >
            {testingAlerts
              ? "Sending test alerts..."
              : "Test Push Alerts (Telegram / Webhook / SMTP)"}
          </button>
          {alertResults && (
            <div className="andando-stack">
              {alertResults.map((res) => (
                <div key={res.channel} className="andando-provider-item">
                  <div>
                    <strong>{res.channel}</strong>
                    <div className="andando-subtle">{res.detail}</div>
                  </div>
                  <span
                    className={`andando-badge ${
                      res.delivered ? "andando-badge-green" : "andando-badge-orange"
                    }`}
                  >
                    {res.delivered ? "Delivered" : "Not configured / Error"}
                  </span>
                </div>
              ))}
            </div>
          )}
        </div>
      </section>
    </div>
  );
}
