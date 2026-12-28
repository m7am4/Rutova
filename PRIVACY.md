# Privacy

No accounts, telemetry or automatic uploads. Playback, settings, library metadata, cached stills and diagnostics are local. Explicitly selected network/UNC files may cause Windows network access.

Policies inspect window identities, geometry, visibility and foreground state; they do not capture screen recordings or typed text, except for the search bar's features below. Cached stills contain selected video content. Diagnostics may include paths, monitor identifiers and process/window/hardware metadata; review/redact them before sharing.

**Updates.** Rutova asks github.com whether there is a newer version when you open the app. It sends nothing about you or your settings. The new installer is downloaded only when you press **Update now**, and it starts only if it is exactly the file that the release lists.

**Move with music.** While this switch is on and the wallpaper can be seen, Rutova listens to the sound your PC plays, only to measure how strong the beat is. It does not use the microphone, and it neither keeps nor sends any sound.

**Video pictures (music card).** Some browsers give Windows only their own logo for a video. When a browser window shows that the video is on YouTube, and the music card is on the desktop, Rutova looks up its title and channel on youtube.com to show its picture. Titles from other sites are never sent.

**Clipboard history (search bar).** What you copy is kept on this PC for the time you pick on the Search page (three months at first), or not at all when you pick **Off**. The files `clipboard.dat` and `clips` in `%LOCALAPPDATA%\Rutova` are locked with your Windows account. Copies that an app marks as private, and copies from known password managers, are never kept. **Keep Nothing from** in the action menu leaves out any other app, and **Delete All** removes everything. Nothing is uploaded.

**File search (search bar).** To find files, the search bar keeps a list of the names, places and change times of your files in `%LOCALAPPDATA%\Rutova\files.dat`. It covers the built-in drives of your PC while the search bar is on, and **Leave Out of Search** in the action menu leaves out any folder. It never lists what is in a file; it only reads `.gitignore` files, to leave out folders that programs make again. The preview reads only the file you picked, and keeps nothing of it. Nothing is sent anywhere.

**Window sizes and layouts (search bar).** Sizes and layouts you save are in `search-windows.json` in the same folder. A layout holds the app, title and place of each open window, so that it can be put back.

**Snippet keywords (search bar).** While at least one snippet has a keyword, the search bar watches the keys you type to notice it. It holds the last few letters in memory only, never saves or sends them, forgets them at every click and app change, and ignores password boxes. Without a keyword nothing is watched. Snippets themselves are saved as readable text in `search-shelf.json`, so do not put passwords in them.

**Notes and focus (search bar).** Notes are readable text files in `%LOCALAPPDATA%\Rutova\notes`; deleted ones stay in `notes\deleted` for 30 days. Focus groups are in `search-focus.json`. While a focus session blocks web sites, and only then, the search bar reads the address shown in the browser window in front to compare it with your list. The address is never saved, logged or sent.

**Order of apps (search bar).** To put your most used apps first, the search bar reads the count that Windows keeps for its own Start: how often and how long you used each app. It is read again each time the bar opens, never copied to a file and never sent anywhere. The Desktop page reads it too, with your newest apps and files, to draw your own Start in its preview, and so does the window where you choose apps.

**Windows key, hyper key and quitting apps (search bar).** While a tap of the Windows key opens the bar, or a hyper key is set, the search bar sees every key press to notice that one key; it saves none of them and sends none anywhere. The Windows key is on at first, and the Search page turns it off. For apps you told it to quit, it notices when they were last in front. The hyper key and quitting apps are off at first.

**Online answers (search bar).** These go online only when you use them, and one switch, **Online answers** on the Search page, turns them off:

- *Money* reads the day's rates from frankfurter.dev. The request says nothing about your question. The rates of last time stay in `search-rates.json`, so that money works without internet.
- *Weather* sends the town you ask for to open-meteo.com. Without a town, geojs.io (or ipwho.is) first tells where your internet address is, as the weather widget on the desktop does. The **Widgets** and **Desktop** pages of the app ask for it the same way, at most every half hour, so that their pictures show your real weather.
- *Shares* sends the short name of the share to Yahoo Finance.
- *Translate* sends the text you type on the Translate page to mymemory.translated.net, a moment after you stop typing. Do not translate secrets with it.

Nothing else you type in the bar is sent. All other answers are kept in memory only.

**Calendars (search bar).** Calendars you add are read from the link you gave, while My Schedule or its card is on screen, and at most every 15 minutes. The links are locked with your Windows account in `calendars.dat`; the events are kept in memory only. Rutova never changes a calendar.

**Now Playing (search bar).** While this card is on, the bar asks Windows for the title that plays. It is not kept.

**Scripts (search bar).** Scripts are read from the one folder you choose, and run only when you start them, with your own rights. What they do is up to the script.

Support/repository links open configured HTTPS pages only when clicked and are disabled while unset. Offline optimization is an explicit temporary operation. Closing the UI exits it completely; active playback remains until Stop & restore. Uninstall preserves user data. There is no automatic crash-report submission.
