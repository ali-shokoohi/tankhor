"use strict";

const identityErrorResponses = new Set([409, 410, 422, 429, 503]);
const identityPanels = new Set(["identity-signin", "identity-privacy"]);

document.addEventListener("htmx:beforeSwap", ({ detail }) => {
  if (identityPanels.has(detail.target?.id) &&
      identityErrorResponses.has(detail.xhr.status) &&
      detail.xhr.getResponseHeader("X-Tankhor-Identity-Panel") === "1") {
    detail.shouldSwap = true;
    detail.isError = false;
  }
});

function prepareIdentityPanel() {
  const panel = document.querySelector("#identity-signin, #identity-privacy");
  if (!panel || panel.dataset.ready) return;
  panel.dataset.ready = "true";
  panel.querySelector("[role=alert]")?.focus();
  const counter = panel.querySelector("[data-retry-seconds]");
  if (!counter) return;
  const deadline = performance.now() + Number(counter.dataset.retrySeconds) * 1000;
  const format = new Intl.NumberFormat(document.documentElement.lang);
  const tick = () => {
    if (!counter.isConnected) return;
    const remaining = Math.max(0, Math.ceil((deadline - performance.now()) / 1000));
    counter.textContent = format.format(remaining);
    if (remaining > 0) window.setTimeout(tick, 1000);
  };
  tick();
}

document.addEventListener("DOMContentLoaded", prepareIdentityPanel);
document.addEventListener("htmx:afterSettle", prepareIdentityPanel);
