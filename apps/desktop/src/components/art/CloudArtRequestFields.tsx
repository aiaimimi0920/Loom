// Compact Cloud Art request fields with collapsible cURL import.
import { useState } from "react";
import { Button, Field, Input, Select, Textarea } from "@neuro/ui";
import { useUiText } from "../../i18n/index.ts";
import type { useAddArtWizardController } from "./useAddArtWizardController";

export function CloudArtRequestFields({ controller }: { controller: ReturnType<typeof useAddArtWizardController> }) {
  const { t } = useUiText();
  const [showCurlImport, setShowCurlImport] = useState(false);
  const {
    bodyText,
    cloudCurlText,
    endpoint,
    headersText,
    importCloudSmartTemplate,
    method,
    setBodyText,
    setCloudCurlText,
    setEndpoint,
    setHeadersText,
    setMethod,
  } = controller;

  return (
    <div className="art-creator-fields">
      <div className="art-creator-cloud-bar">
        <Field label={t("art.wizard.cloud.method")}>
          <Select value={method} onChange={(event) => setMethod(event.target.value)}>
            <option value="POST">POST</option>
            <option value="GET">GET</option>
            <option value="PUT">PUT</option>
            <option value="PATCH">PATCH</option>
            <option value="DELETE">DELETE</option>
          </Select>
        </Field>
        <Field label={t("art.wizard.cloud.endpoint")}>
          <Input
            value={endpoint}
            onChange={(event) => setEndpoint(event.target.value)}
            placeholder="https://"
          />
        </Field>
        <Button
          variant="secondary"
          type="button"
          onClick={() => setShowCurlImport((prev) => !prev)}
        >
          {t("art.wizard.cloud.importCurl")}
        </Button>
      </div>

      {showCurlImport ? (
        <div className="art-creator-field--wide art-creator-curl-box">
          <Textarea
            compact
            value={cloudCurlText}
            placeholder="curl ..."
            onChange={(event) => setCloudCurlText(event.target.value)}
            spellCheck={false}
          />
          <div className="art-creator-curl-box__actions">
            <Button
              compact
              variant="secondary"
              type="button"
              onClick={() => {
                importCloudSmartTemplate();
                setShowCurlImport(false);
              }}
            >
              {t("art.wizard.script.parse")}
            </Button>
          </div>
        </div>
      ) : null}

      <div className="art-creator-cloud-pair">
        <Field label={t("art.wizard.cloud.headers")}>
          <Textarea
            compact
            value={headersText}
            onChange={(event) => setHeadersText(event.target.value)}
            spellCheck={false}
          />
        </Field>
        <Field label={t("art.wizard.cloud.body")}>
          <Textarea compact value={bodyText} onChange={(event) => setBodyText(event.target.value)} spellCheck={false} />
        </Field>
      </div>
    </div>
  );
}
