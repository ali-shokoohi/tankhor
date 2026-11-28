// Both submit buttons belong to the original form, so native validation runs
// before either submit event. Delegation also covers htmx fragment updates.
document.addEventListener('submit', event => {
  const form = event.target;
  if (!(form instanceof HTMLFormElement) || form.id !== 'publish-form') return;
  const dialog = document.getElementById('publication-confirmation');
  if (!(dialog instanceof HTMLDialogElement) || typeof dialog.showModal !== 'function') return;
  if (dialog.open && event.submitter === dialog.querySelector('[data-confirm-publication]')) {
    dialog.close();
    return;
  }
  event.preventDefault();
  if (!dialog.open) dialog.showModal();
});
