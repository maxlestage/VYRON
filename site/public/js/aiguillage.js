// On GitHub Pages there is one 404 page for every address, the French one.
// For an address in English or Spanish, go to the page of that language, the
// address typed carried after the #. Never from that page itself: no loop.
(function () {
  var s = document.currentScript, page = s.dataset.page, fin = new RegExp(s.dataset.fin + "$");
  var p = location.pathname, m = p.match(/^([/][^/]+)?[/](en|es)[/]/);
  if (m && !fin.test(p)) location.replace(m[0] + page + "#" + p + location.search);
})();
