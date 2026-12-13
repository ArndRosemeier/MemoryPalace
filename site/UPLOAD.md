# Putting the website on your server

The site is plain static files: no PHP, no database, no build step.

## What to upload

Everything in this `site/` folder **except this file**:

```
index.html
style.css
site.js
fonts/   (4 .woff2 fonts and their OFL licence texts)
img/     (screenshots and icons)
```

Copy them into the web root of your server (or a subfolder such as
`/memorypalace/`; all links inside are relative, so any folder works).

- **FTP/SFTP program** (FileZilla, WinSCP): connect to your server, open the
  web folder (often `public_html`, `htdocs` or `www`), drag the files and the
  two folders across.
- **From a command line** (replace the address and folder):
  ```
  scp -r index.html style.css site.js fonts img you@yourserver:/var/www/html/
  ```
  or `rsync -av --exclude UPLOAD.md site/ you@yourserver:/var/www/html/`

## You upload it once

The installer itself is **not** on your server. The download buttons point to

```
https://github.com/ArndRosemeier/MemoryPalace/releases/latest/download/MemoryPalace-Setup.exe
```

and every push to `main` builds a new installer on GitHub and publishes it
there as the newest release. The version number, its date, the installer's
size and the "What's new" list are read from GitHub when a visitor opens the
page. So a new version shows up on the site by itself; upload the site again
only when the site itself changes (new screenshots, new text).

If you would rather serve the installer from your own server: download
`MemoryPalace-Setup.exe` from the release page, upload it next to
`index.html`, and replace the two GitHub download links in `index.html`
with `MemoryPalace-Setup.exe`.

## Optional

- **HTTPS**: the page fetches from GitHub over HTTPS and works on plain HTTP
  too, but a certificate (Let's Encrypt is free) is worth having.
- **Caching**: the images and fonts never change under the same name, so a
  long cache time for `img/` and `fonts/` is safe.
- **Preview**: the social media preview image is `img/og.jpg`. Some sites
  want an absolute address there: replace `img/og.jpg` in the
  `og:image` line of `index.html` with `https://your.domain/img/og.jpg`.

## Code signing (later, optional)

The installer is not signed, so Windows SmartScreen shows "Windows protected
your PC" until a visitor clicks *More info* > *Run anyway* (the page says so).
To remove the warning, sign the installer with a code signing certificate:

- **Azure Trusted Signing** (Microsoft, about 10 US$ a month, for individuals
  with a verified identity) signs from GitHub Actions directly.
- **SignPath Foundation**: free code signing for open source projects, after
  an application.
- A classic OV/EV certificate from a certificate authority (roughly 200 to
  400 US$ a year).

Once a certificate exists, one signing step goes into
`.github/workflows/windows-installer.yml` before the release is published.
