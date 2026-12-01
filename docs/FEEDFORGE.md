FeedForge in the library
------------------------
[FeedForge](https://feedforge.org) is a community catalog of feedpak songs.
With your own FeedForge access key, quickRS lists that catalog in the library
next to your own songs and downloads a song into your songs folder with one
click.

**Experimental, and off unless you turn it on.** FeedForge has not yet said
whether apps other than feedBack may use its service. Until it has, the switch
stays off by default, and with it off quickRS asks FeedForge nothing.

* [Before you turn it on](#before-you-turn-it-on)
* [Connecting](#connecting)
* [Browsing](#browsing)
* [Downloading](#downloading)
* [What is sent where](#what-is-sent-where)
* [Limits](#limits)
* [The key's end, and disconnecting](#the-keys-end-and-disconnecting)
* [When something goes wrong](#when-something-goes-wrong)


### Before you turn it on

* FeedForge lists songs that players uploaded. It hosts no files: each listing
  points at a file on another host (Dropbox, Google Drive and others). Nobody
  at quickRS has checked those files.
* You are responsible for having the right to use what you download.
* quickRS never asks for your FeedForge password or your Discord login. It
  works with an access key that you make on feedforge.org and can take back
  there at any time.


### Connecting

1. Open Settings (`F2`) > *Library* and scroll to *FEEDFORGE*.
2. Turn on *List FeedForge in the library*.

   ![The FeedForge card, off](../screenshots/feedforge-off.png)

3. On feedforge.org, open *Profile* > *Connected apps* and create an access
   key. It starts with `ffp_`. *Open feedforge.org* in the card takes you to
   the site.
4. Paste the key in the box and press *Connect*. The box shows dots, not the
   key.

   ![The FeedForge card before connecting](../screenshots/feedforge-notice.png)

quickRS checks the key with FeedForge. When it is accepted, the card shows
whose key it is, the key's last four characters, and the day it ends. A key
FeedForge does not accept is not saved.

![The FeedForge card, connected](../screenshots/feedforge-connected.png)

The first time, quickRS then reads the whole catalog, page by page. Songs are
listed as they arrive. Closing quickRS in the middle is fine: the next start
carries on from the page it reached. After that, each start (and *Sync now*)
asks only for what changed and what was removed.


### Browsing

Once a key is stored, *FeedForge* appears in the library's sidebar, under
*Saved licks*. Your own songs stay the first thing the library shows.

![The FeedForge page](../screenshots/feedforge-library.png)

* Type to search titles, artists, albums and charters. `Esc` clears the
  search.
* `Tab` (or the *Sort* key) goes through *Newest*, *Title*, *Title Z-A*,
  *Artist* and *Year*.
* Each row shows the title, artist, album and year, who charted it, the
  tuning, the parts, the length and the file's size.
* Two listings of the same song by different charters are two rows, each with
  its charter's name. Each downloads as its own song.

Searching and sorting use the copy of the catalog on your computer. They ask
FeedForge nothing, and work with no connection.

Not in this version: FeedForge's cover pictures are not fetched, so a listing
shows a plain tile until the song is downloaded. Browsing by artist is the
*Artist* sort.


### Downloading

Select a song and press `Enter` (or *Download* on its row). The download is
shown on the downloads card at the bottom left, the same card TONE3000
captures use, with *Cancel* while it runs.

![Downloads under way](../screenshots/feedforge-downloads.png)

* Songs download one at a time. Others wait their turn.
* The file goes to a `FeedForge` folder inside the first songs folder you
  added, named `Artist - Title (ff-xxxxxxxx).feedpak`. If you have no songs
  folder yet, quickRS makes one in its data folder and adds it to the library.
* When it arrives the library reads the folder again. The row then says *in
  your library*, and `Enter` plays it. From then on it is a song like any
  other: it plays with no connection.
* quickRS fetches from **Dropbox** links, **Google Drive** links and direct
  links to a song package. For any other host (MediaFire, Proton Drive, MEGA)
  the card names the host and offers *Open in browser*: download the file
  there and put it in a songs folder yourself. Proton Drive links are
  encrypted in the browser, so there is no plain file address to fetch.

A downloaded file is treated as untrusted. quickRS accepts it only when it
came over HTTPS, is under 300 MB, is recognisably a song package, and holds no
file path that points outside the package. A web page sent in place of the
song (a busy host does that) is refused. Nothing that fails these checks is
left in your songs folder, and nothing downloaded is ever run.

![Downloads that did not arrive](../screenshots/feedforge-downloads-failed.png)


### What is sent where

| To | What | When |
|---|---|---|
| feedforge.org | your access key, and the name `quickRS-feedforge/<version>` | every request below |
| feedforge.org | a check of the key | when you connect, and at each start |
| feedforge.org | requests for catalog pages and for the list of removed songs | the first sync, then each start and *Sync now* |
| feedforge.org | one request for a song's link | each download |
| the file's host | a request for the file, with no key and no cookie | each download |

* The key is kept in your system's credential store (the Keychain on a Mac,
  Credential Manager on Windows, the Secret Service on Linux), never in
  `config.json` or any other file of quickRS's, and it is not written to the
  log. On a Mac the system may ask whether quickRS may use the saved key,
  again after an update.
* The key is sent only to feedforge.org, over HTTPS.
* quickRS names itself honestly to FeedForge. If FeedForge's firewall refuses
  it, quickRS says so and stops. It does not pretend to be a browser or
  another app.
* Your songs, scores and recordings are not sent anywhere.


### Limits

FeedForge's own limits, as its responses stated them on 2026-12-01: 120
catalog requests a minute and 10,000 a day, 60 download requests a minute and
2,000 a day, for each account.

quickRS stays far inside them: one catalog request every 1.5 seconds and at
most 1,500 a day, and at most 15 download requests a minute. When FeedForge
still answers "slow down", quickRS waits as long as FeedForge asks and says
the sync is paused. A first sync that runs out of the day's requests carries
on the next day.


### The key's end, and disconnecting

* The card shows the day the key ends. From 30 days before, the card and the
  FeedForge page warn about it. Make a new key on feedforge.org and use
  *Replace key*.

  ![A key close to its end](../screenshots/feedforge-expiring.png)

* When FeedForge no longer accepts the key, quickRS stops syncing and says so.
  The catalog copy stays listed; downloads need a new key.

  ![A key FeedForge no longer accepts](../screenshots/feedforge-expired.png)

* *Disconnect* deletes the key from the credential store and the catalog copy
  from your computer. FeedForge leaves the sidebar. Songs you downloaded stay
  in your library.
* Turning the switch off stops the sync and drops the downloads that were
  waiting. The key and the catalog copy stay until you disconnect.


### When something goes wrong

* **"FeedForge didn't accept that key"**: the key was mistyped, taken back or
  has ended. Nothing was saved. Make a new one under *Profile* > *Connected
  apps*.
* **"The key couldn't be checked this time"**: no connection to FeedForge.
  The catalog copy is still listed; *Sync now* tries again.
* **"The host sent a web page, not the song"**: the file's host is busy or the
  file is gone. *Retry* later.
* **"quickRS can't fetch from ..."**: a host quickRS has no way to fetch from.
  Use *Open in browser*.
* **"This song is no longer on FeedForge"**: the listing was removed. It
  leaves the list.
* **"FeedForge's firewall refused quickRS"**: FeedForge does not let this app
  in. Turn the switch off; there is nothing to work around.
