// The intro plays once per visit: back on the home page, it is not shown again.
// A classic script, run before the intro is drawn, so it never flashes.
try {
  if (sessionStorage.getItem("vyron-intro")) document.documentElement.classList.add("sans-intro");
  else sessionStorage.setItem("vyron-intro", "1");
} catch (e) {}
