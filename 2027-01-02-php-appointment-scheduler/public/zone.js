// The server can't see the visitor's time zone, but the browser knows it. Without this script, the list still works.
const select = document.querySelector('select[data-guess]');
const mine = Intl.DateTimeFormat().resolvedOptions().timeZone;
if (select && mine && mine !== select.value) {
  const url = new URL(location.href);
  url.searchParams.set('tz', mine);
  location.replace(url);
}
