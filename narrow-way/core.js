/* Narrow Way core: prompt bank, answer matching, rarity scoring, daily pick.
   Runs in the browser (window.NarrowWay) and in Node (module.exports). */
(function (root) {
  "use strict";

  const CFG = {
    summit: 2285,      // Jebel Musa (Mount Sinai), metres
    stepMax: 330,      // metres for a perfectly rare answer
    minFrac: 0.1,      // a valid answer always earns 10% of stepMax
    floorShare: 0.01,  // share at or below this earns the full stepMax
    priorN: 12,        // pseudo-climbers in the prior
    perDay: 7,
    seconds: 30,
    weights: { "!": 30, "+": 8, "": 1 },
  };

  // Answers: "Canonical|alias|alias". Prefix ! = top-of-mind, + = common.
  // drop: extra words ignored for that prompt only.
  const BANK = [
    { id: "books", g: "books", q: "Name a book of the Bible", ref: "Any canon, Genesis to Revelation",
      a: ["!Genesis", "+Exodus", "Leviticus", "Numbers", "Deuteronomy", "Joshua|josue", "Judges", "+Ruth",
        "1 Samuel|samuel|1 kingdoms", "2 Samuel|2 kingdoms", "1 Kings|kings|3 kingdoms|3 kings", "2 Kings|4 kingdoms|4 kings",
        "1 Chronicles|chronicles|1 paralipomenon", "2 Chronicles|2 paralipomenon", "Ezra|1 esdras", "Nehemiah|2 esdras",
        "+Esther", "+Job", "!Psalms|psalm|psalter", "+Proverbs|proverb", "Ecclesiastes|qoheleth|ecclesiaste",
        "Song of Solomon|song of songs|canticles|canticle of canticles", "+Isaiah|isaias", "Jeremiah|jeremias",
        "Lamentations", "Ezekiel|ezechiel", "+Daniel", "Hosea|osee", "Joel", "Amos", "Obadiah|abdias", "+Jonah|jonas",
        "Micah|micheas", "Nahum", "Habakkuk|habacuc", "Zephaniah|sophonias", "Haggai|aggeus", "Zechariah|zacharias",
        "Malachi|malachias", "+Matthew", "+Mark", "+Luke", "+John", "Acts|acts apostles", "+Romans",
        "1 Corinthians|corinthians", "2 Corinthians", "Galatians", "Ephesians", "Philippians", "Colossians",
        "1 Thessalonians|thessalonians", "2 Thessalonians", "1 Timothy|timothy", "2 Timothy", "Titus", "Philemon",
        "Hebrews", "James", "1 Peter|peter", "2 Peter", "1 John", "2 John", "3 John", "Jude",
        "!Revelation|revelations|apocalypse|revelation john", "Tobit|tobias", "Judith", "Wisdom|wisdom solomon",
        "Sirach|ecclesiasticus|ben sira", "Baruch", "1 Maccabees|maccabees|machabees|1 machabees", "2 Maccabees|2 machabees"] },

    { id: "apostles", g: "apostles", q: "Name one of the twelve apostles", ref: "Matthew 10:2–4, Acts 1:26",
      a: ["!Peter|simon peter|simon|cephas", "+Andrew", "+James|james son zebedee|james greater|james zebedee",
        "!John|john son zebedee|beloved disciple", "Philip", "Bartholomew|nathanael|nathaniel",
        "+Thomas|didymus|doubting thomas", "+Matthew|levi", "James son of Alphaeus|james less|james alphaeus|james lesser",
        "Thaddaeus|thaddeus|jude|judas son james|lebbaeus|judas thaddaeus|jude thaddeus",
        "Simon the Zealot|simon zealot|simon canaanite|simon zelotes|simon cananaean",
        "!Judas Iscariot|judas|iscariot", "Matthias"] },

    { id: "jacob", g: "sons", q: "Name a son of Jacob", ref: "Genesis 35:23–26",
      a: ["+Reuben|ruben", "Simeon", "+Levi", "+Judah|juda", "Dan", "Naphtali|nephtali", "Gad", "Asher|aser",
        "Issachar", "Zebulun|zebulon|zabulon", "!Joseph", "!Benjamin"] },

    { id: "davidsons", g: "sons", q: "Name a son of King David", ref: "2 Samuel 3:2–5, 1 Chronicles 3:1–9",
      a: ["+Amnon", "!Absalom", "!Solomon", "+Adonijah", "+Nathan", "Chileab|kileab", "Shephatiah", "Ithream",
        "Shammua|shimea|shammuah", "Shobab", "Ibhar", "Elishua", "Elishama", "Nepheg", "Japhia",
        "Eliada|beeliada", "Eliphelet|elpelet|eliphalet", "Nogah"] },

    { id: "plagues", g: "exodus", q: "Name a plague of Egypt", ref: "Exodus 7–12",
      a: ["!Water to blood|blood|water into blood|river blood|nile blood|water turned blood", "!Frogs",
        "Gnats|lice|mosquitoes|sand flies|gnat|louse", "Flies|swarms flies|swarm flies|insects",
        "Death of livestock|livestock|cattle|murrain|livestock disease|cattle disease|dead cattle|pestilence|death livestock",
        "+Boils|sores|boil", "+Hail|hailstorm|hail fire", "!Locusts|grasshoppers", "+Darkness|dark",
        "+Death of the firstborn|firstborn|death firstborn|killing firstborn|death firstborn sons|passover"] },

    { id: "fruit", g: "virtues", q: "Name a fruit of the Spirit", ref: "Galatians 5:22–23",
      a: ["!Love|charity", "!Joy", "!Peace", "+Patience|longsuffering|long suffering|forbearance",
        "+Kindness|benignity", "Goodness", "Faithfulness|faith|fidelity", "Gentleness|meekness|mildness",
        "Self-control|self control|temperance|continency|selfcontrol"] },

    { id: "armor", g: "virtues", q: "Name a piece of the armour of God", ref: "Ephesians 6:13–17",
      a: ["+Belt of truth|belt|girdle truth|girdle", "+Breastplate of righteousness|breastplate|breastplate justice",
        "+Shoes of the gospel of peace|shoes|feet shod|gospel peace|sandals|boots", "!Shield of faith|shield",
        "!Helmet of salvation|helmet", "!Sword of the Spirit|sword|word god|sword spirit"] },

    { id: "miracles", g: "jesus", q: "Name a miracle Jesus performed", ref: "The four Gospels",
      drop: ["jesus", "miracle", "healing", "healed", "heals", "heal", "raising", "raised", "cleansing", "cleansed",
        "casting", "cast", "out", "turning", "turned", "he", "his"],
      a: ["!Water into wine|water wine|wedding cana|cana|water to wine",
        "!Feeding the 5,000|feeding 5000|feeding five thousand|5000|five thousand|five loaves two fish|loaves fishes|feeding multitude|loaves",
        "Feeding the 4,000|feeding 4000|feeding four thousand|4000|four thousand|seven loaves",
        "!Walking on water|walking water|walked water|walking sea|walks water",
        "+Calming the storm|calming storm|calming sea|stilling storm|calm storm|calmed storm|storm",
        "+Raising Lazarus|lazarus", "Raising Jairus's daughter|jairus daughter|jairus|jairuss daughter",
        "Raising the widow's son at Nain|widow nain son|son widow nain|nain|widows son nain",
        "Blind Bartimaeus|bartimaeus|blind bartimaeus", "Man born blind|man born blind|blind man siloam|siloam",
        "Blind man at Bethsaida|blind man bethsaida|bethsaida", "Two blind men|two blind men",
        "+The blind|blind|blind man|blind men|sight blind|restoring sight",
        "Paralysed man let down through the roof|paralytic|paralyzed man|paralysed man|man lowered roof|lowered through roof|roof|paralyzed",
        "Man at the pool of Bethesda|bethesda|pool bethesda|man bethesda|invalid bethesda",
        "+Ten lepers|ten lepers|10 lepers", "A leper|leper|lepers|leprosy",
        "Centurion's servant|centurions servant|centurion|roman soldiers servant",
        "Peter's mother-in-law|peters mother law|mother law|peters mother",
        "Woman with the issue of blood|issue blood|bleeding woman|woman bleeding|woman issue blood|hemorrhage|woman touched his cloak|woman touched hem",
        "Legion, the Gerasene demoniac|legion|gerasene demoniac|gadarene demoniac|demons into pigs|pigs|swine|demoniac",
        "Miraculous catch of fish|catch fish|great catch fish|draught fishes|net full fish|large catch fish|fish",
        "Withering the fig tree|fig tree|cursing fig tree|cursed fig tree|withered fig tree",
        "Coin in the fish's mouth|coin fish|fish coin|coin fishs mouth|temple tax",
        "Malchus's ear|malchus|servants ear|ear|restoring ear",
        "Deaf and mute man|deaf mute|deaf man|ephphatha|deaf", "Man with a withered hand|withered hand|shriveled hand|withered",
        "Woman bent over|crippled woman|bent woman|woman bent", "Man with dropsy|dropsy",
        "Official's son|officials son|nobleman son|noblemans son|royal officials son",
        "Syrophoenician woman's daughter|syrophoenician|canaanite womans daughter|syrophoenician daughter",
        "Boy with a demon|demon possessed boy|epileptic boy|boy demon|possessed boy",
        "+Casting out demons|demons|demon|exorcism|evil spirits|unclean spirit",
        "The sick|sick|healing sick", "His resurrection|resurrection|rising dead|rose again|rising from dead",
        "Transfiguration"] },

    { id: "parables", g: "jesus2", q: "Name a parable Jesus told", ref: "Matthew, Mark, Luke",
      drop: ["parable", "parables", "story", "jesus"],
      a: ["!Good Samaritan|samaritan", "!Prodigal Son|prodigal|lost son", "!Lost Sheep|ninety nine sheep|99 sheep",
        "+Lost Coin|coin", "+Sower|four soils|soils|seeds|farmer", "+Mustard Seed|mustard",
        "+Talents|bags gold", "Minas|pounds|ten minas", "+Ten Virgins|ten bridesmaids|wise foolish virgins|ten maidens|virgins|bridesmaids",
        "+Wise and Foolish Builders|house rock|wise man built his house|two builders|house sand|wise builder|builders|wise foolish builders",
        "Wheat and Tares|wheat weeds|tares|weeds", "Leaven|yeast", "Hidden Treasure|treasure field|treasure",
        "Pearl of Great Price|pearl|merchant pearl|pearl great value", "Net|dragnet|fishing net",
        "Unforgiving Servant|unmerciful servant|wicked servant|unforgiving debtor",
        "Workers in the Vineyard|laborers vineyard|labourers vineyard|vineyard workers|workers vineyard",
        "Two Sons", "Wicked Tenants|wicked husbandmen|tenants|vineyard tenants|wicked vinedressers",
        "Wedding Banquet|wedding feast|marriage feast|great banquet|great supper|wedding",
        "Rich Fool|bigger barns|rich man barns|barns", "Rich Man and Lazarus|lazarus rich man|dives lazarus|lazarus",
        "Persistent Widow|unjust judge|importunate widow|widow", "Pharisee and the Tax Collector|pharisee publican|tax collector|pharisee",
        "Friend at Midnight|persistent friend|friend night", "Barren Fig Tree|fig tree",
        "Good Shepherd|shepherd", "Lamp under a Bushel|lamp stand|lamp under basket|candle under bushel|lamp|candle",
        "Growing Seed|seed growing secretly|growing seed", "Sheep and Goats|sheep goats",
        "Shrewd Manager|unjust steward|dishonest manager|unrighteous steward|shrewd steward",
        "Two Debtors|moneylender|creditor two debtors", "New Wine in Old Wineskins|new wine|wineskins|old wineskins",
        "New Cloth on an Old Garment|new patch|old garment|patch", "Faithful Servant|faithful wise servant|wise servant",
        "Tower Builder|counting cost|building tower|tower", "Places of Honour|lowest seat|wedding seat|places honor|best seats",
        "Fig Tree Budding|budding fig tree|fig tree leaves"] },

    { id: "otwomen", g: "women", q: "Name a woman in the Old Testament", ref: "Genesis to Malachi",
      a: ["!Eve", "!Sarah|sarai|sara", "Hagar|agar", "+Rebekah|rebecca|rebecka", "+Leah|lia", "+Rachel", "Dinah|dina",
        "Tamar|thamar", "+Miriam|mary moses", "Zipporah|sephora", "Jochebed", "+Rahab", "+Deborah|debbora", "Jael|jahel",
        "+Delilah|dalila", "+Naomi|noemi", "!Ruth", "Orpah", "+Hannah|anna samuel", "Peninnah|phenenna", "Michal",
        "Abigail", "+Bathsheba|bethsabee", "+Jezebel", "!Esther|hadassah", "Vashti", "Huldah|holda", "Athaliah",
        "Abishag", "Gomer", "Shiphrah", "Puah", "Asenath", "Keturah|cetura", "Bilhah|bala", "Zilpah|zelpha", "Adah",
        "Zillah", "Naamah", "Milcah", "Lot's wife|lots wife", "Queen of Sheba|sheba", "Medium of Endor|witch endor|endor",
        "Achsah|axa", "Rizpah", "Ahinoam", "Maacah", "Jehosheba|jehoshabeath", "Zeruiah", "Jemimah|jemima",
        "Keziah|kezia", "Keren-happuch|kerenhappuch|keren happuch", "Mahlah", "Hoglah", "Tirzah", "Serah",
        "Basemath|bashemath", "Mehetabel", "Potiphar's wife|potiphars wife", "Widow of Zarephath|zarephath",
        "Shunammite woman|shunammite", "Jephthah's daughter|jephthahs daughter", "Abital", "Haggith", "Eglah",
        "Noadiah", "Judith", "Sarah, wife of Tobias|sara tobias", "Susanna"] },

    { id: "ntwomen", g: "women", q: "Name a woman in the New Testament", ref: "Matthew to Revelation",
      a: ["!Mary, mother of Jesus|mary|virgin mary|mother mary|mary mother jesus|blessed virgin", "!Mary Magdalene|magdalene|mary magdala|magdalena",
        "!Martha", "+Mary of Bethany|mary sister martha|mary bethany", "+Elizabeth|elisabeth", "+Anna|anna prophetess",
        "Salome", "Herodias", "Joanna", "Susanna", "+Dorcas|tabitha", "+Lydia", "+Priscilla|prisca", "Phoebe|phebe",
        "Sapphira", "Rhoda", "Eunice", "Lois", "Damaris", "Euodia|euodias", "Syntyche", "Junia|junias", "Chloe",
        "Drusilla", "Bernice|berenice", "Candace", "Claudia", "Mary, wife of Clopas|mary clopas|mary cleophas|mary wife clopas",
        "Mary, mother of James|mary mother james|other mary", "Tryphena", "Tryphosa", "Persis", "Julia", "Nympha",
        "Apphia", "Samaritan woman at the well|woman well|samaritan woman|woman at well", "Mary, mother of John Mark|mary mother mark",
        "Herod's daughter|daughter herodias", "Peter's mother-in-law|peters mother law", "Widow with two coins|widows mite|poor widow", "Widow of Nain|nain", "Pilate's wife|pilates wife"] },

    { id: "judges", g: "rulers", q: "Name a judge of Israel", ref: "Judges 3–16, 1 Samuel 1–8",
      a: ["Othniel", "+Ehud|aod", "Shamgar", "!Deborah|debbora", "Barak", "!Gideon|jerubbaal|gedeon",
        "Tola", "Jair", "+Jephthah|jephte", "Ibzan|abesan", "Elon|ahialon", "Abdon", "!Samson",
        "+Eli|heli", "+Samuel", "Joel (son of Samuel)|joel", "Abijah (son of Samuel)|abijah|abia"] },

    { id: "kings", g: "rulers", q: "Name a king or queen of Israel or Judah", ref: "1 Samuel to 2 Chronicles",
      a: ["!Saul", "!David", "!Solomon", "Ish-bosheth|ishbosheth|ishbaal|isboseth", "+Rehoboam|roboam",
        "+Jeroboam|jeroboam 1", "Jeroboam II|jeroboam 2", "Nadab", "Baasha", "Elah", "Zimri", "Tibni", "Omri",
        "+Ahab|achab", "Ahaziah|ochozias", "Jehoram|joram", "Jehu", "Jehoahaz", "Jehoash|joash",
        "Zechariah|zachariah|zacharias", "Shallum", "Menahem", "Pekahiah", "Pekah", "Hoshea|osee",
        "Abijah|abijam|abia", "Asa", "Jehoshaphat|josaphat", "Athaliah", "Amaziah", "Uzziah|azariah|ozias",
        "Jotham", "Ahaz|achaz", "+Hezekiah|ezechias", "Manasseh|manasses", "Amon", "+Josiah|josias",
        "Jehoiakim|eliakim|joakim", "Jehoiachin|jeconiah|coniah|jechonias", "Zedekiah|mattaniah|sedecias"] },

    { id: "prophets", g: "prophets", q: "Name a prophet", ref: "Old and New Testaments",
      a: ["!Isaiah|isaias|esaias", "!Jeremiah|jeremias|jeremy", "+Ezekiel|ezechiel", "+Daniel", "Hosea|osee",
        "Joel", "Amos", "Obadiah|abdias", "+Jonah|jonas", "Micah|micheas", "Nahum", "Habakkuk|habacuc",
        "Zephaniah|sophonias", "Haggai|aggeus", "Zechariah|zacharias", "Malachi|malachias", "!Elijah|elias",
        "+Elisha|eliseus", "+Samuel", "Nathan", "Gad", "!Moses", "Aaron", "Deborah", "Miriam", "Huldah", "Anna",
        "Agabus", "+John the Baptist|john baptist|baptist|john", "Balaam", "Ahijah", "Micaiah", "Jehu",
        "Hanani", "Shemaiah", "Oded", "Azariah", "Iddo", "Uriah|urijah", "Enoch", "Abraham", "Silas",
        "Judas Barsabbas|barsabbas", "Jesus|christ"] },

    { id: "animals", g: "nature", q: "Name an animal mentioned in the Bible", ref: "Genesis to Revelation",
      a: ["!Lion|lioness", "!Lamb", "+Sheep|ram|ewe|flock", "!Donkey|ass|colt|foal|jackass", "Mule", "+Horse",
        "+Camel", "+Ox|oxen|bull|cow|cattle|calf|heifer|bullock|golden calf", "+Goat|kid|scapegoat", "Dog",
        "Pig|swine|hog", "Bear", "Wolf", "Leopard", "Fox", "Jackal", "Deer|hart|hind|stag|doe", "Gazelle|roe|roebuck",
        "Ibex|wild goat", "Antelope", "Wild ox", "Hyena", "Ape|monkey|baboon", "Hare|rabbit",
        "Rock badger|coney|hyrax|rock hyrax", "Mouse|mice|rat", "Mole", "Weasel", "Badger",
        "Behemoth|hippopotamus|hippo", "Leviathan|crocodile", "Unicorn", "!Serpent|snake", "Viper|adder|asp|cobra",
        "Lizard|gecko|chameleon|skink", "Tortoise", "Frog", "+Fish", "+Great fish|whale|big fish",
        "+Dove|pigeon|turtledove|turtle dove|turtle", "+Raven|crow", "Eagle", "Sparrow", "Owl", "Ostrich",
        "Stork", "Hawk|falcon|kite", "Vulture|buzzard", "Quail", "Rooster|cock|chicken", "Hen|chick",
        "Peacock|peafowl", "Crane", "Swallow", "Pelican", "Heron", "Partridge", "Cormorant", "Bittern", "Bat",
        "Bee|honeybee", "Hornet|wasp", "Ant", "Locust|grasshopper|cricket", "Fly", "Gnat|lice|louse", "Flea",
        "Moth", "Spider", "Scorpion", "Worm|maggot", "Leech|horseleech", "Snail", "Dragon"] },

    { id: "paul", g: "paul", q: "Name a place Paul visited", ref: "Acts 9–28",
      a: ["!Damascus", "+Jerusalem", "+Antioch|pisidian antioch|syrian antioch", "Tarsus", "Cyprus", "Salamis", "Paphos",
        "Perga", "Iconium", "Lystra", "Derbe", "Attalia", "Troas", "Samothrace", "Neapolis", "+Philippi",
        "Amphipolis", "Apollonia", "+Thessalonica", "Berea|beroea", "+Athens", "!Corinth", "Cenchreae|cenchrea",
        "!Ephesus", "Caesarea", "!Rome", "+Malta|melita", "Crete", "Syracuse", "Rhegium", "Puteoli", "Sidon", "Myra",
        "Fair Havens", "Miletus", "Tyre", "Ptolemais", "Rhodes", "Cos|coos", "Patara", "Mitylene", "Chios", "Samos",
        "Assos", "Arabia", "Galatia", "Macedonia", "Achaia", "Seleucia", "Illyricum", "Phrygia", "Cilicia", "Syria",
        "Three Taverns|three inns", "Forum of Appius|appii forum|appius forum"] },

    { id: "mountains", g: "places", q: "Name a mountain or hill in the Bible", ref: "Genesis to Revelation",
      a: ["!Sinai|horeb", "!Ararat", "+Moriah", "+Carmel", "!Zion|sion", "!Mount of Olives|olives|olivet",
        "+Hermon|sirion|senir|shenir", "Tabor", "+Nebo", "Pisgah", "Gilboa", "Gerizim", "Ebal", "Hor", "Seir",
        "Lebanon", "Gilead", "+Calvary|golgotha|skull|place skull", "Paran", "Bashan", "Perazim", "Mizar",
        "Zalmon", "Peor", "Abarim", "Amana", "Ephraim|hill country ephraim", "Gaash", "Hachilah", "Moreh",
        "Zemaraim", "Halak"] },

    { id: "waters", g: "places2", q: "Name a river, sea, lake or pool in the Bible", ref: "Genesis to Revelation",
      a: ["!Jordan", "!Nile", "+Euphrates", "+Tigris|hiddekel", "Pishon|pison", "Gihon", "!Red Sea|reed sea",
        "+Dead Sea|salt sea", "!Sea of Galilee|galilee|gennesaret|tiberias|kinneret|chinnereth|lake galilee",
        "Mediterranean|great sea", "Jabbok", "Kishon", "Arnon", "Kidron|kedron|cedron", "Abana", "Pharpar",
        "Chebar|kebar", "Ulai", "Pool of Siloam|siloam", "Pool of Bethesda|bethesda|bethzatha", "Cherith|kerith",
        "Besor", "Zered", "Ahava", "Waters of Merom|merom", "Marah", "Habor"] },

    { id: "instruments", g: "worship", q: "Name a musical instrument in the Bible", ref: "Psalm 150, Daniel 3",
      a: ["!Harp", "+Lyre", "!Trumpet", "+Shofar|rams horn|ram horn", "Horn|cornet", "+Cymbals|cymbal",
        "+Tambourine|timbrel|tabret|drum|tambour", "+Flute|pipe", "Lute", "Psaltery", "Sackbut|trigon",
        "Dulcimer|bagpipe", "Organ", "Bells", "Castanets|sistrum", "Zither",
        "Ten-stringed instrument|ten stringed|ten strings|instrument ten strings", "Gong|sounding brass"] },

    { id: "churches", g: "revelation", q: "Name one of the seven churches of Revelation", ref: "Revelation 2–3",
      a: ["!Ephesus", "+Smyrna", "Pergamum|pergamos|pergamon", "Thyatira", "Sardis", "+Philadelphia", "!Laodicea"] },

    { id: "raised", g: "life", q: "Name someone raised from the dead", ref: "1 Kings 17 to Acts 20",
      a: ["!Lazarus", "!Jesus|christ|jesus christ", "+Jairus's daughter|jairus daughter|jairus|jairuss daughter",
        "Widow of Nain's son|son widow nain|widow nain son|nain", "+Dorcas|tabitha", "+Eutychus",
        "Widow of Zarephath's son|son widow zarephath|zarephath|widow zarephath son",
        "Shunammite woman's son|shunammite son|shunammite|shunammites son",
        "Man thrown into Elisha's grave|elisha bones|man touched elisha bones|elisha grave|elishas bones",
        "Saints at the crucifixion|saints|holy people|many saints", "Two witnesses"] },

    { id: "companions", g: "paul2", q: "Name someone who travelled or worked with Paul", ref: "Acts, the Epistles",
      a: ["!Barnabas", "!Silas|silvanus", "!Timothy|timotheus", "+Luke", "+John Mark|mark", "+Titus", "Aquila",
        "Priscilla|prisca", "Apollos", "Aristarchus", "Tychicus", "Trophimus", "Epaphras", "Epaphroditus", "Demas",
        "Onesimus", "Erastus", "Gaius", "Sopater|sosipater", "Secundus", "Crescens", "Artemas", "Zenas", "Jason",
        "Onesiphorus", "Philemon", "Lydia", "Phoebe|phebe", "Archippus"] },

    { id: "onechapter", g: "books", q: "Name a book of the Bible with only one chapter", ref: "Five books",
      a: ["+Obadiah|abdias", "!Philemon", "2 John", "3 John", "!Jude"] },

    { id: "food", g: "table", q: "Name a food or drink in the Bible", ref: "Genesis to Revelation",
      a: ["!Bread|loaf|loaves", "!Manna", "!Wine", "!Fish", "+Water", "+Milk", "+Honey|honeycomb", "+Figs|fig",
        "+Grapes|grape", "+Olive oil|olives|olive|oil", "Pomegranate", "Dates", "Raisins|raisin cakes",
        "Almonds", "Pistachios|nuts", "Lentil stew|lentils|pottage|red stew|lentil", "Beans", "Barley", "Wheat",
        "Grain|corn", "Cucumbers", "Melons", "Leeks", "Onions", "Garlic", "Quail", "+Locusts", "Apples|apple",
        "Salt", "Vinegar|sour wine", "Butter|curds", "Cheese", "Eggs|egg", "Meat", "+Lamb|passover lamb",
        "Goat|kid", "Fatted calf|veal|calf", "Unleavened bread|matzah", "Cakes|cake", "Mustard", "Cumin",
        "Coriander", "Mint", "Dill|anise", "Bitter herbs|herbs", "Pods|husks|carob", "Venison|game", "Beer|strong drink",
        "Mandrakes", "Broth"] },

    { id: "gems", g: "treasure", q: "Name a precious stone or metal in the Bible", ref: "Exodus 28, Revelation 21",
      a: ["!Gold", "!Silver", "+Bronze|brass|copper", "Iron", "Tin", "Lead", "!Pearl|pearls", "+Diamond", "+Ruby",
        "+Emerald", "+Sapphire", "+Onyx", "Topaz", "Jasper", "Amethyst", "Beryl", "Chrysolite",
        "Carnelian|sardius|sardine|sard", "Chalcedony", "Chrysoprase|chrysoprasus", "Jacinth|hyacinth", "Agate",
        "Sardonyx", "Turquoise", "Carbuncle", "Ligure", "Lapis lazuli|lapis", "Coral", "Crystal", "Bdellium",
        "Alabaster", "Ivory"] },

    { id: "commandments", g: "law", q: "Name one of the Ten Commandments", ref: "Exodus 20:1–17",
      drop: ["thou", "shalt", "shall", "you", "your", "thy", "do", "dont", "not", "no", "never", "must", "commandment",
        "thee", "any", "make", "take", "bear", "give", "commit", "have", "it", "holy", "day", "me", "before",
        "against", "neighbor", "neighbour", "neighbors", "neighbours", "thine"],
      a: ["+No other gods|other gods|other gods before me|worship only god|one god|only god|other gods before",
        "No idols|idols|idol|graven image|graven images|carved image|images|idolatry|worship idols",
        "Do not misuse God's name|name vain|lords name vain|gods name vain|vain|blasphemy|misuse gods name|swear|curse",
        "Keep the Sabbath|sabbath|remember sabbath|remember sabbath keep|keep sabbath|rest",
        "+Honour your parents|honor father mother|honour father mother|honor parents|honour parents|parents|respect parents|obey parents|honor thy father mother",
        "!Do not murder|kill|murder|killing",
        "+Do not commit adultery|adultery|cheat",
        "!Do not steal|steal|stealing|theft",
        "!Do not lie|lie|lying|false witness|false testimony|lie neighbor",
        "Do not covet|covet|coveting|covet neighbors wife|covet neighbors house|envy|jealousy"] },

    { id: "iam", g: "jesus3", q: "Finish one of Jesus' “I am” sayings", ref: "John 6–15, Revelation",
      drop: ["1", "am", "jesus", "said", "is", "he", "says"],
      a: ["!Bread of life|bread", "!Light of the world|light", "+Door|gate|door sheep|gate sheep|door sheepfold",
        "!Good shepherd|shepherd", "+Resurrection and the life|resurrection|resurrection life",
        "!Way, the truth and the life|way|truth|way truth life", "+True vine|vine",
        "Alpha and Omega|alpha omega|first last|beginning end", "Before Abraham was, I am|before abraham was|before abraham",
        "Messiah|christ", "Son of God", "Bright morning star|morning star|root offspring david|root david"] },

    { id: "danielbook", g: "prophets2", q: "Name someone in the book of Daniel", ref: "Daniel 1–12",
      a: ["!Daniel|belteshazzar|baltassar", "+Shadrach|hananiah|sidrach", "+Meshach|mishael|misach",
        "+Abednego|azariah|abed nego|abdenago", "!Nebuchadnezzar|nebuchadrezzar|nabuchodonosor",
        "+Belshazzar|baltasar", "+Darius|darius mede", "Cyrus", "Gabriel", "Michael", "Ashpenaz|asphenez", "Arioch",
        "Jehoiakim|joakim", "Ancient of Days", "Son of Man", "Susanna", "Habakkuk|habacuc"] },

    { id: "genesis5", g: "lines", q: "Name someone listed in Genesis 5", ref: "Adam to the sons of Noah",
      a: ["!Adam", "+Seth", "Enosh|enos", "Kenan|cainan", "Mahalalel|mahalaleel|malaleel", "Jared|jared",
        "+Enoch|henoch", "!Methuselah|mathusala", "Lamech", "!Noah|noe", "Shem|sem", "Ham|cham", "Japheth"] },

    { id: "genealogy", g: "lines", q: "Name someone in Jesus' family line in Matthew 1", ref: "Matthew 1:1–16",
      a: ["!Abraham", "+Isaac", "+Jacob", "Judah|judas", "Perez|phares", "Zerah|zara", "Tamar|thamar", "Hezron|esrom",
        "Ram|aram", "Amminadab|aminadab", "Nahshon|naasson", "Salmon", "Rahab", "+Boaz|booz", "+Ruth", "Obed",
        "+Jesse", "!David", "+Solomon", "Bathsheba|uriahs wife|wife uriah", "Rehoboam|roboam", "Abijah|abia",
        "Asa|asaph", "Jehoshaphat|josaphat", "Jehoram|joram", "Uzziah|ozias", "Jotham|joatham", "Ahaz|achaz",
        "Hezekiah|ezekias", "Manasseh|manasses", "Amon|amos", "Josiah|josias", "Jeconiah|jechonias",
        "Shealtiel|salathiel", "Zerubbabel|zorobabel", "Abihud|abiud", "Eliakim", "Azor", "Zadok|sadoc",
        "Akim|achim", "Elihud|eliud", "Eleazar", "Matthan", "!Joseph", "+Mary", "Jesus|christ"] },

    { id: "tabernacle", g: "worship2", q: "Name an object in the Tabernacle or Temple", ref: "Exodus 25–30, 1 Kings 6–7",
      a: ["!Ark of the Covenant|ark|ark covenant|ark testimony", "!Lampstand|menorah|candlestick|golden lampstand|lamp",
        "+Table of showbread|showbread|shewbread|bread presence|table", "+Altar of incense|incense altar|golden altar|incense",
        "!Bronze altar|altar burnt offering|brazen altar|altar", "Laver|bronze basin|basin|washbasin|bronze laver",
        "+Veil|curtain|veil temple|temple curtain", "+Mercy seat|atonement cover", "Cherubim|cherubs|cherub",
        "+Holy of Holies|most holy place|holiest", "Holy Place", "Courtyard|court|outer court",
        "Bronze Sea|molten sea|sea", "Pillars Jachin and Boaz|jachin|boaz|pillars|jachin boaz",
        "Aaron's rod|aarons staff|rod budded|aarons rod|aaron rod", "Jar of manna|pot manna|golden jar|manna",
        "+Tablets of the Law|stone tablets|tablets|ten commandments", "Urim and Thummim|urim|thummim",
        "Ephod", "Breastpiece|breastplate", "Censer|golden censer"] },

    { id: "znames", g: "letters", q: "Name a person in the Bible whose name starts with Z", ref: "Genesis to Revelation",
      a: ["!Zacchaeus|zaccheus|zacheus", "!Zechariah|zacharias|zachariah", "+Zebedee", "+Zedekiah",
        "+Zerubbabel|zorobabel", "+Zipporah", "Zilpah", "Zebulun|zebulon", "Zephaniah", "Zadok", "Zimri",
        "Zeruiah", "Zelophehad", "Zophar", "Zeresh", "Zenas", "Zebah", "Zalmunna", "Zillah", "Ziba", "Zerah",
        "Zabdi", "Zibiah", "Zeeb"] },

    { id: "shepherds", g: "people", q: "Name a shepherd in the Bible", ref: "Genesis 4 to Luke 2",
      a: ["+Abel", "Abraham", "Isaac", "+Jacob", "Rachel", "Joseph", "!Moses", "Zipporah", "Jethro|reuel",
        "!David", "+Amos", "+Jesus|good shepherd|christ", "+Shepherds at Bethlehem|shepherds|bethlehem shepherds|nativity shepherds",
        "Lot", "Laban", "Nabal", "Doeg", "Mesha"] },

    { id: "angels", g: "heaven", q: "Name an angel or heavenly being in the Bible", ref: "Genesis to Revelation",
      a: ["!Gabriel", "!Michael|michael archangel", "+Satan|lucifer|devil", "+Cherubim|cherub|cherubs",
        "+Seraphim|seraph|seraphs", "Abaddon|apollyon", "Raphael", "Angel of the Lord",
        "Four living creatures|living creatures", "Elders|twenty four elders|24 elders", "Legion|demons",
        "Beelzebub|beelzebul"] },

    { id: "epistles", g: "books", q: "Name a letter (epistle) in the New Testament", ref: "Romans to Jude",
      a: ["!Romans", "!1 Corinthians|corinthians", "+2 Corinthians", "+Galatians", "!Ephesians", "+Philippians",
        "+Colossians", "1 Thessalonians|thessalonians", "2 Thessalonians", "1 Timothy|timothy", "2 Timothy",
        "Titus", "Philemon", "+Hebrews", "+James", "1 Peter|peter", "2 Peter", "1 John|john", "2 John", "3 John", "Jude"] },
  ];

  const NUMS = { first: "1", "1st": "1", i: "1", one: "1", second: "2", "2nd": "2", ii: "2", two: "2",
    third: "3", "3rd": "3", iii: "3", three: "3", fourth: "4", "4th": "4", iv: "4" };
  const DROP = new Set(["the", "a", "an", "of", "and", "st", "saint", "mount", "mt", "book", "king", "queen",
    "prophet", "apostle", "letter", "epistle", "gospel", "according", "to", "in", "at", "on", "from", "by", "for", "with"]);

  function tokens(s, drop) {
    return String(s).toLowerCase().normalize("NFD").replace(/[̀-ͯ]/g, "")
      .replace(/(\d),(\d)/g, "$1$2").replace(/['’`]/g, "").replace(/(\w)-(?=\w)/g, "$1").replace(/&/g, " and ")
      .replace(/[^a-z0-9]+/g, " ").trim().split(" ")
      .filter(Boolean).map((t) => NUMS[t] || t)
      .filter((t) => !DROP.has(t) && !(drop && drop.has(t)));
  }
  const keyOf = (toks) => toks.join("");
  const singular = (toks) => toks.map((t) => (t.length > 3 && /[^s]s$/.test(t) ? t.slice(0, -1) : t)).join("");

  function lev(a, b, max) {
    if (Math.abs(a.length - b.length) > max) return max + 1;
    let prev = Array.from({ length: b.length + 1 }, (_, j) => j);
    for (let i = 1; i <= a.length; i++) {
      const cur = [i];
      let best = i;
      for (let j = 1; j <= b.length; j++) {
        cur[j] = Math.min(prev[j] + 1, cur[j - 1] + 1, prev[j - 1] + (a[i - 1] === b[j - 1] ? 0 : 1));
        if (cur[j] < best) best = cur[j];
      }
      if (best > max) return max + 1;
      prev = cur;
    }
    return prev[b.length];
  }

  // Build lookup tables once per prompt.
  function prepare(p) {
    if (p._ready) return p;
    const drop = p.drop ? new Set(p.drop) : null;
    p._drop = drop;
    p.names = []; p.w = []; p.keys = new Map(); p.collisions = [];
    p.a.forEach((raw, i) => {
      const tier = raw[0] === "!" || raw[0] === "+" ? raw[0] : "";
      const parts = raw.slice(tier.length).split("|");
      p.names.push(parts[0]);
      p.w.push(CFG.weights[tier]);
      parts.forEach((alias) => {
        const t = tokens(alias, drop);
        for (const k of [keyOf(t), singular(t)]) {
          if (!k) continue;
          const had = p.keys.get(k);
          if (had === undefined) p.keys.set(k, i);
          else if (had !== i) p.collisions.push(`${k}: ${p.names[had]} / ${parts[0]}`);
        }
      });
    });
    p.W = p.w.reduce((s, x) => s + x, 0);
    p._ready = true;
    return p;
  }
  BANK.forEach(prepare);

  /** Match free text to an answer index. Returns {i, name} or {i:-1, reason}. */
  function match(p, input) {
    prepare(p);
    const t = tokens(input, p._drop);
    if (!t.length) return { i: -1, reason: "empty" };
    const exact = p.keys.get(keyOf(t)) ?? p.keys.get(singular(t));
    if (exact !== undefined) return { i: exact, name: p.names[exact] };
    const k = singular(t);
    const max = k.length <= 3 ? 0 : k.length <= 5 ? 1 : 2;
    if (!max) return { i: -1, reason: "unknown" };
    let best = max + 1, hits = new Set();
    for (const [key, i] of p.keys) {
      const d = lev(k, key, max);
      if (d < best) { best = d; hits = new Set([i]); }
      else if (d === best) hits.add(i);
    }
    if (best <= max && hits.size === 1) { const i = [...hits][0]; return { i, name: p.names[i] }; }
    return { i: -1, reason: hits.size > 1 && best <= max ? "ambiguous" : "unknown" };
  }

  /** Share of climbers expected to give answer i, blending real counts with the prior. */
  function share(p, i, counts, total) {
    prepare(p);
    const c = (counts && counts[i]) || 0;
    return (c + CFG.priorN * (p.w[i] / p.W)) / ((total || 0) + CFG.priorN);
  }
  function metresFor(s) {
    const r = Math.log(1 / s) / Math.log(1 / CFG.floorShare);
    const f = CFG.minFrac + (1 - CFG.minFrac) * Math.min(1, Math.max(0, r));
    return Math.round(CFG.stepMax * f);
  }
  const score = (p, i, counts, total) => (i < 0 ? 0 : metresFor(share(p, i, counts, total)));

  /** Answers ranked by expected share, for the reveal panel. */
  function ranked(p, counts, total) {
    prepare(p);
    return p.names.map((name, i) => ({ i, name, s: share(p, i, counts, total), n: (counts && counts[i]) || 0 }))
      .sort((x, y) => y.s - x.s || x.name.localeCompare(y.name));
  }

  // Seeded daily pick.
  function hash(str) { let h = 2166136261; for (const ch of str) { h ^= ch.charCodeAt(0); h = Math.imul(h, 16777619); } return h >>> 0; }
  function rng(seed) { let s = seed || 1; return () => { s = (s + 0x6d2b79f5) | 0; let t = Math.imul(s ^ (s >>> 15), 1 | s); t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t; return ((t ^ (t >>> 14)) >>> 0) / 4294967296; }; }
  function dayKey(d) { return (d || new Date()).toISOString().slice(0, 10); }
  function daily(key) {
    const r = rng(hash("narrow-way:" + key));
    const order = BANK.map((_, i) => i);
    for (let i = order.length - 1; i > 0; i--) { const j = Math.floor(r() * (i + 1)); [order[i], order[j]] = [order[j], order[i]]; }
    const used = new Set(), pick = [];
    for (const i of order) { if (used.has(BANK[i].g)) continue; used.add(BANK[i].g); pick.push(BANK[i]); if (pick.length === CFG.perDay) break; }
    return pick;
  }

  /** Tally today's records: counts[k][answerIndex], totals[k]. Skips the viewer's own record. */
  function tally(records, selfId) {
    const counts = Array.from({ length: CFG.perDay }, () => ({}));
    const totals = Array(CFG.perDay).fill(0);
    for (const r of records) {
      if (!r || r.id === selfId || !Array.isArray(r.a)) continue;
      r.a.slice(0, CFG.perDay).forEach((i, k) => {
        if (Number.isInteger(i) && i >= 0) { counts[k][i] = (counts[k][i] || 0) + 1; totals[k]++; }
      });
    }
    return { counts, totals };
  }

  function streak(hist, key) {
    let n = 0; const d = new Date(key + "T00:00:00Z");
    while (hist && hist[dayKey(d)] !== undefined) { n++; d.setUTCDate(d.getUTCDate() - 1); }
    return n;
  }

  const api = { CFG, BANK, tokens, match, share, metresFor, score, ranked, daily, dayKey, tally, streak, prepare };
  if (typeof module === "object" && module.exports) module.exports = api;
  else root.NarrowWay = api;
})(typeof globalThis !== "undefined" ? globalThis : this);
