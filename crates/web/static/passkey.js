(() => {
  "use strict";
  const form = document.querySelector('form[action$="/passkey/finish"]');
  const output = document.getElementById("passkey-options");
  const status = document.getElementById("passkey-status");
  if (!form || !output || !status) return;

  const action = form.getAttribute("action");
  const create = action === "/console/enrol/passkey/finish";
  if (!create && action !== "/console/sign-in/passkey/finish") return;
  let pending = false;
  form.addEventListener("submit", async (event) => {
    if (form.elements.response.value) return;
    event.preventDefault();
    if (pending) return;
    pending = true;
    try {
      const options = JSON.parse(output.textContent).publicKey;
      // Native parsers decode only the schema's base64url fields to ArrayBuffer.
      const publicKey = create
        ? PublicKeyCredential.parseCreationOptionsFromJSON(options)
        : PublicKeyCredential.parseRequestOptionsFromJSON(options);
      if (!publicKey.challenge.byteLength || (create && (!publicKey.user.id.byteLength || !publicKey.pubKeyCredParams.length))) throw new Error();
      const credential = create
        ? await navigator.credentials.create({ publicKey })
        : await navigator.credentials.get({ publicKey });
      form.elements.response.value = JSON.stringify(credential.toJSON());
      form.requestSubmit();
    } catch {
      status.textContent = status.dataset.failure;
    } finally {
      pending = false;
    }
  });
})();
