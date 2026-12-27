// Adds a link to the designed site in the top bar. mdBook has no setting for
// extra menu links; `path_to_root` is defined by every page it generates.
(() => {
    const buttons = document.querySelector('#menu-bar .right-buttons, #mdbook-menu-bar .right-buttons, .right-buttons');
    if (!buttons) return;
    const link = document.createElement('a');
    link.href = `${path_to_root}../web/index.html`;
    link.title = 'Web version';
    link.setAttribute('aria-label', 'Web version');
    // Same icon font and markup as mdBook's own print and repository buttons.
    const icon = document.createElement('i');
    icon.className = 'fa fa-globe';
    link.append(icon);
    buttons.prepend(link);
})();
