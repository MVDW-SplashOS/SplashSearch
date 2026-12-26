# SplashSearch

Finds files by their name, by the words in them, and by what can be seen in
pictures and films: `cat`, `hond op het strand`, `invoice 2026`. All of it on
this computer: nothing is sent anywhere. For the overview of SplashShell and
for SplashFiles.

```
splash-search red car        # the files, and for a film the moment
splash-search --scan         # look at what is new now
splash-search --watch        # the same, and go on with what changes (the service)
splash-search --forget       # delete the index
splash-search --status       # how far it is
splash-search --tags FILE    # what a picture shows, in words
splash-search --rescan PATH  # look again at a file or folder; without PATH at everything
```

## Scanning

A user service looks at every file in the home folder, or in the folders chosen
in Settings (`~/.config/splash-search/settings.json`, see
`client/src/settings.rs`), once and keeps what it
found in `~/.local/share/splash-search/index.db`; a file that moves is not
looked at again. It only gets processor time that nothing else wants. On a
battery films wait for the mains, and below 40 % everything does.

- **Documents** (`content.rs`): PDF, also scanned paper, Word, Excel,
  PowerPoint, OpenDocument, EPUB, RTF, web pages and plain text. Source code,
  settings and logs too; they come after the documents.
- **Pictures**: the text in them, by SplashOCR, and what they show: the whole
  picture and 29 parts of it, for what is small.
- **Films** (`film.rs`): a moment every second, or every few in a long one, when
  something changed. A long film goes on where it was after a restart.
- **Music**: title, artist, album.

Not looked at: hidden files and folders, `node_modules` and other folders with
a `CACHEDIR.TAG`, other disks
(unless chosen), pictures in folders with a `.git`. A file named
`.nomedia` or `.trackerignore` closes a folder for it. What is said in a film is
not listened to.

### When a file is looked at again

`again.rs` decides, and `files` in the index keeps what it needs for that:

- its size or date changed;
- it was replaced by another one with the same size and date: its status
  changed, and what is at its beginning or end (`mark`). Other rights, a tag or
  another place are no reason;
- this program sees more in that kind of file now: other models, other words in
  `data/tags.txt`, or a higher number in `HOW`. Each file keeps how it was
  looked at (`by`). The old results stay until it is its turn;
- somebody asks: `--rescan`.

What takes no model goes first: the names at once, then the words in documents
and the tags of music and films. Without the models (`models.txt`) that is all
there is, and pictures and films wait until they are there.

## What can be seen

Google's SigLIP 2 (base, 224 pixels; Apache-2.0), run by
[RTen](https://github.com/robertknight/rten), turns a picture and words, in
some hundred languages, into directions; they are close when the words are
about the picture. Any words will do. `models.txt`
names the files, `./fetch-models.sh` gets them into `models/`.

Measured on 300 photos of COCO with its 80 kinds of objects, as mean average
precision:

| | objects over 3 % of the photo | smaller ones |
|---|---|---|
| 8-bit vision model (on 200 photos) | 0.66 | |
| 16-bit, the whole photo | 0.82 | 0.58 |
| 16-bit, with four parts (this) | 0.90 | 0.66 |

384 pixels instead of 224 made no difference. `LIKE` in `query.rs` is where a
picture counts as showing something.

### Tags

Besides that a picture gets up to some 250 tags, of the 10,772 words in
`data/tags.txt` (the tag list of Recognize Anything, Apache-2.0, and classes of
Open Images, CC BY 4.0; a `~` marks a rare one). For those it is cut into 4, 9
and 16 parts as well. On 96 other photos, with the objects of LVIS:

| tagged, of what is there | tags a photo | over 3 % of the photo | 0.4 to 3 % | smaller |
|---|---|---|---|---|
| 5 looks, likeness only | 150 | 0.70 | 0.42 | 0.28 |
| 30 looks, likeness only | 150 | 0.72 | 0.57 | 0.38 |
| and with rare and vague words held back | 120 | 0.77 | 0.62 | 0.41 |
| the same with more tags (this) | 210 | 0.82 | 0.70 | 0.46 |

4 % of the things that are surely not in a photo are tagged all the same. After a change of `data/tags.txt`: `cargo run --release
--example tags -- PHOTOS`.

Tags somebody gives a file are in its extended attribute `user.xdg.tags`, as
other file managers do it: they move along with it, and the file stays as it is.

### Mistakes

For a word that is in no name and no tag, and in hardly any document, files are
found by the one it looks like most as well (`client/src/typo.rs`: up to two
letters wrong, missing, doubled or swapped), and the answer says so in `meant`.
Two only for a common thing that can be seen, one for a word of the files that is
there much more often: else words of other languages would be taken for mistakes.
What was typed is never left out.

## For apps

`client/` is `splash-search-client`, without GTK. It runs `splash-search
--serve` while somebody searches: the words are answered at once, what can be
seen some 0.1 s later, and small pictures when asked for. `seen_tags`, `own_tags`,
`add_tags` and `remove_tag` are for the tags of a file.

## Building and testing

```
./fetch-models.sh
cargo build --release
SPLASH_OCR_MODELS=../SplashOCR/models cargo test --release --workspace
```

`SPLASH_SEARCH` names another program for the apps, `SPLASH_SEARCH_MODELS`
another folder of models (`/usr/share/splash-search`). It needs ffmpeg, poppler
and SQLite with FTS5.
