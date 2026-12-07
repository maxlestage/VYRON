// Puts back in the address bar the address carried after the # by aiguillage.js.
if (location.hash.slice(0, 2) == "#/") history.replaceState(null, "", location.hash.slice(1));
