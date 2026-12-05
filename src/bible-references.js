(function () {
  var catalog = __ARCHIVEWIKI_BIBLE_CATALOG__;
  var books = Object.freeze(catalog.map(function (book) {
    Object.freeze(book.chapters);
    return Object.freeze(book);
  }));
  var byId = new Map();
  var byName = new Map();

  var aliases = {
    genesis: ["gen", "ge", "gn"],
    exodus: ["exod", "exo", "ex"],
    leviticus: ["lev", "lv"],
    numbers: ["num", "numb", "nm", "nb"],
    deuteronomy: ["deut", "deu", "dt"],
    joshua: ["josh", "jos"],
    judges: ["judg", "jdg"],
    ruth: ["ru", "rth"],
    "1_samuel": ["1 sam", "1 sa", "1 sm"],
    "2_samuel": ["2 sam", "2 sa", "2 sm"],
    "1_kings": ["1 kgs", "1 ki", "1 kg"],
    "2_kings": ["2 kgs", "2 ki", "2 kg"],
    "1_chronicles": ["1 chron", "1 chr", "1 ch"],
    "2_chronicles": ["2 chron", "2 chr", "2 ch"],
    ezra: ["ezr"],
    nehemiah: ["neh", "ne"],
    esther: ["est", "esth"],
    job: ["jb"],
    psalms: ["psalm", "ps", "psa", "pss"],
    proverbs: ["prov", "pro", "pr"],
    ecclesiastes: ["eccles", "eccl", "ecc", "qoheleth"],
    song_of_solomon: ["song of songs", "song", "songs", "sos", "canticles", "canticle of canticles", "cant"],
    isaiah: ["isa", "is"],
    jeremiah: ["jer", "je", "jr"],
    lamentations: ["lam", "la"],
    ezekiel: ["ezek", "eze", "ezk"],
    daniel: ["dan", "da", "dn"],
    hosea: ["hos", "ho"],
    joel: ["jl"],
    amos: ["am"],
    obadiah: ["obad", "ob"],
    jonah: ["jon", "jnh"],
    micah: ["mic", "mi"],
    nahum: ["nah", "na"],
    habakkuk: ["hab", "hb"],
    zephaniah: ["zeph", "zep", "zp"],
    haggai: ["hag", "hg"],
    zechariah: ["zech", "zec", "zc"],
    malachi: ["mal", "ml"],
    matthew: ["matt", "mat", "mt"],
    mark: ["mrk", "mar", "mk"],
    luke: ["luk", "lk"],
    john: ["joh", "jhn", "jn"],
    acts: ["acts of the apostles", "act", "ac"],
    romans: ["rom", "ro", "rm"],
    "1_corinthians": ["1 cor", "1 co"],
    "2_corinthians": ["2 cor", "2 co"],
    galatians: ["gal", "ga"],
    ephesians: ["eph", "ep"],
    philippians: ["phil", "php", "pp"],
    colossians: ["col"],
    "1_thessalonians": ["1 thess", "1 thes", "1 th"],
    "2_thessalonians": ["2 thess", "2 thes", "2 th"],
    "1_timothy": ["1 tim", "1 ti", "1 tm"],
    "2_timothy": ["2 tim", "2 ti", "2 tm"],
    titus: ["tit", "ti"],
    philemon: ["philem", "phlm", "phm"],
    hebrews: ["heb"],
    james: ["jas", "jam", "jm"],
    "1_peter": ["1 pet", "1 pe", "1 pt"],
    "2_peter": ["2 pet", "2 pe", "2 pt"],
    "1_john": ["1 joh", "1 jhn", "1 jn"],
    "2_john": ["2 joh", "2 jhn", "2 jn"],
    "3_john": ["3 joh", "3 jhn", "3 jn"],
    jude: ["jd"],
    revelation: ["revelations", "rev", "rv", "apocalypse"],
    tobit: ["tob"],
    judith: ["jdt", "judi"],
    esther_greek: ["greek esther", "esther greek", "esth gr", "est gr", "estg"],
    wisdom: ["wisdom of solomon", "wis", "wisd"],
    sirach: ["ecclesiasticus", "ecclus", "ben sira", "sir"],
    baruch: ["bar"],
    "1_maccabees": ["1 macc", "1 mac"],
    "2_maccabees": ["2 macc", "2 mac"],
    "3_maccabees": ["3 macc", "3 mac"],
    "4_maccabees": ["4 macc", "4 mac"],
    "1_esdras": ["1 esd"],
    "2_esdras": ["2 esd"],
    prayer_of_manasses: ["prayer of manasseh", "prayer of manaseh", "pr man", "prman", "prmanasses"],
    psalm_151: ["psalms 151", "ps 151", "psa 151", "pss 151"],
    daniel_greek: ["greek daniel", "daniel greek", "dan gr", "dag"]
  };
  var ordinalNumbers = {
    "i": "1", "ii": "2", "iii": "3", "iv": "4",
    first: "1", second: "2", third: "3", fourth: "4"
  };

  function bookKey(name) {
    return name.normalize("NFKC").toLowerCase()
      .replace(/[_.()-]/g, " ")
      .trim()
      .replace(/\s+/g, " ")
      .replace(/^([1-4])(?:st|nd|rd|th)(?=\s|[a-z])/u, "$1 ")
      .replace(/^(first|second|third|fourth|iv|iii|ii|i)\s/u, function (_, ordinal) {
        return ordinalNumbers[ordinal] + " ";
      })
      .replace(/\s/g, "");
  }

  books.forEach(function (book) {
    byId.set(book.id, book);
    [book.id, book.title].concat(aliases[book.id] || []).forEach(function (name) {
      var key = bookKey(name);
      // Keep an ambiguous shorthand unresolved, even if a new alias is added later.
      byName.set(key, !byName.has(key) || byName.get(key) === book ? book : null);
    });
  });

  function reference(book, chapter, firstVerse, lastVerse) {
    if (!book || (chapter !== null && !book.chapters.includes(chapter))) return null;
    if (firstVerse !== null && (firstVerse < 1 || lastVerse < firstVerse)) return null;
    return { book: book, chapter: chapter, firstVerse: firstVerse, lastVerse: lastVerse };
  }

  function parse(input) {
    if (typeof input !== "string") return null;
    var text = input.normalize("NFKC").trim();
    if (!text || text.length > 120) return null;
    var wholeBook = byName.get(bookKey(text));
    if (wholeBook) return reference(wholeBook, null, null, null);

    // The separately bundled Psalm 151 is commonly cited as "Psalm 151:3".
    var psalm = text.match(/^(.+?151)\s*[:.]\s*([0-9]{1,3})(?:\s*[-\u2010-\u2015\u2212]\s*([0-9]{1,3}))?$/u);
    var psalmBook = psalm && byName.get(bookKey(psalm[1]));
    if (psalmBook && psalmBook.id === "psalm_151") {
      return reference(psalmBook, 1, Number(psalm[2]), Number(psalm[3] || psalm[2]));
    }

    var match = text.match(/^(.+?)\s*([0-9]{1,3})(?:\s*[:.]\s*([0-9]{1,3}))?(?:\s*[-\u2010-\u2015\u2212]\s*([0-9]{1,3}))?$/u);
    if (!match) return null;
    var book = byName.get(bookKey(match[1]));
    var chapter = Number(match[2]);
    var firstVerse = match[3] === undefined ? null : Number(match[3]);
    var lastVerse = match[4] === undefined ? firstVerse : Number(match[4]);
    // Keep the bare chapter number as a chapter link and accept other numbers or a range as verses.
    if (firstVerse === null && book?.chapters.length === 1 && (chapter !== book.chapters[0] || lastVerse !== null)) {
      return reference(book, book.chapters[0], chapter, lastVerse ?? chapter);
    }
    if (firstVerse === null && lastVerse !== null) return null;
    return reference(book, chapter, firstVerse, lastVerse);
  }

  function format(ref) {
    if (!ref || !ref.book) return "";
    if (ref.chapter === null) return ref.book.title;
    var label = ref.book.title;
    if (ref.book.id !== "psalm_151" || ref.firstVerse === null) label += " " + ref.chapter;
    if (ref.firstVerse !== null) {
      label += ":" + ref.firstVerse;
      if (ref.lastVerse !== ref.firstVerse) label += "–" + ref.lastVerse;
    }
    return label;
  }

  function formatVerseRanges(verses) {
    var sorted = Array.from(new Set(verses)).sort(function (a, b) { return a - b; });
    var ranges = [];
    for (var i = 0; i < sorted.length; i++) {
      var first = sorted[i];
      var last = first;
      while (sorted[i + 1] === last + 1) {
        i++;
        last = sorted[i];
      }
      ranges.push(first === last ? String(first) : first + "–" + last);
    }
    return ranges.join(", ");
  }

  window.archivewikiBibleReferences = Object.freeze({
    books: books,
    book: function (id) { return byId.get(id) || null; },
    parse: parse,
    format: format,
    formatVerseRanges: formatVerseRanges
  });
})();
