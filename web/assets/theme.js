// Runs before the page is drawn, so a chosen theme never flashes. Without a
// choice the theme follows the device. The docs (mdBook) share the choice.
(function () {
  var root = document.documentElement;
  root.classList.add('js');
  try {
    var theme = localStorage.getItem('reliakit-theme');
    if (theme !== 'light' && theme !== 'dark') {
      var book = localStorage.getItem('mdbook-theme');
      theme = book === 'light' || book === 'rust' ? 'light'
        : book === 'navy' || book === 'coal' || book === 'ayu' ? 'dark' : null;
    }
    if (theme) root.setAttribute('data-theme', theme);
  } catch (e) {
    // Storage can be blocked; the device theme applies.
  }
})();
