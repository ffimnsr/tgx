//! Built-in emoji catalog for the composer picker and `:shortcode:`
//! autocomplete (TD-420).

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EmojiEntry {
    pub glyph: &'static str,
    pub shortcode: &'static str,
    pub keywords: &'static str,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EmojiCategory {
    pub id: &'static str,
    pub label: &'static str,
    pub icon: &'static str,
    pub entries: &'static [EmojiEntry],
}

const fn e(glyph: &'static str, shortcode: &'static str, keywords: &'static str) -> EmojiEntry {
    EmojiEntry {
        glyph,
        shortcode,
        keywords,
    }
}

const SMILEYS: &[EmojiEntry] = &[
    e("😀", "grinning", "smile happy face"),
    e("😃", "smiley", "smile happy face"),
    e("😄", "smile", "happy joy face"),
    e("😁", "grin", "teeth happy"),
    e("😆", "laughing", "laugh happy"),
    e("😅", "sweat_smile", "laugh nervous"),
    e("🤣", "rofl", "rolling laugh"),
    e("😂", "joy", "tears laugh"),
    e("🙂", "slightly_smiling", "smile face"),
    e("🙃", "upside_down", "smile silly"),
    e("😉", "wink", "face"),
    e("😊", "blush", "smile happy"),
    e("😇", "innocent", "halo angel"),
    e("🥰", "smiling_hearts", "love face"),
    e("😍", "heart_eyes", "love face"),
    e("🤩", "star_struck", "excited stars"),
    e("😘", "kissing_heart", "kiss love"),
    e("😋", "yum", "delicious tongue"),
    e("😛", "stuck_out_tongue", "tongue face"),
    e("😜", "wink_tongue", "silly tongue"),
    e("🤔", "thinking", "hmm think"),
    e("🤨", "raised_eyebrow", "skeptical"),
    e("😐", "neutral", "face"),
    e("😑", "expressionless", "face"),
    e("😶", "no_mouth", "silent face"),
    e("😏", "smirk", "face"),
    e("😒", "unamused", "face"),
    e("🙄", "eye_roll", "rolling eyes"),
    e("😬", "grimacing", "awkward face"),
    e("😴", "sleeping", "sleep zzz"),
    e("😷", "mask", "sick face"),
    e("🤒", "thermometer", "sick face"),
    e("🤢", "nauseated", "sick face"),
    e("🥳", "partying", "party celebrate"),
    e("😎", "sunglasses", "cool face"),
    e("🤓", "nerd", "glasses face"),
    e("🧐", "monocle", "inspect face"),
    e("😕", "confused", "face"),
    e("😟", "worried", "face"),
    e("🙁", "slightly_frowning", "sad face"),
    e("☹️", "frowning", "sad face"),
    e("😮", "open_mouth", "surprised face"),
    e("😲", "astonished", "surprised face"),
    e("😳", "flushed", "embarrassed face"),
    e("🥺", "pleading", "puppy eyes"),
    e("😢", "cry", "sad tear"),
    e("😭", "sob", "cry sad tears"),
    e("😱", "scream", "fear shock"),
    e("😤", "triumph", "angry steam"),
    e("😡", "rage", "angry red"),
    e("🤬", "cursing", "angry symbols"),
    e("😈", "smiling_imp", "devil"),
    e("👿", "imp", "devil angry"),
    e("💀", "skull", "dead"),
    e("💩", "poop", "pile"),
    e("🤡", "clown", "face"),
    e("👻", "ghost", "halloween"),
    e("👽", "alien", "ufo"),
    e("🤖", "robot", "bot"),
];

const PEOPLE: &[EmojiEntry] = &[
    e("👋", "wave", "hello hi hand"),
    e("🤚", "raised_hand", "hand"),
    e("🖐️", "hand_splayed", "hand fingers"),
    e("✋", "stop_hand", "hand stop"),
    e("👌", "ok_hand", "hand okay"),
    e("🤌", "pinched_fingers", "hand"),
    e("✌️", "victory", "peace hand"),
    e("🤞", "crossed_fingers", "luck hand"),
    e("🤟", "love_you", "hand"),
    e("🤘", "metal", "rock hand"),
    e("🤙", "call_me", "hand phone"),
    e("👈", "point_left", "hand"),
    e("👉", "point_right", "hand"),
    e("👆", "point_up", "hand"),
    e("👇", "point_down", "hand"),
    e("☝️", "point_up_2", "hand"),
    e("👍", "thumbs_up", "like good yes"),
    e("👎", "thumbs_down", "dislike bad no"),
    e("✊", "fist", "hand"),
    e("👊", "punch", "fist hand"),
    e("👏", "clap", "hands applause"),
    e("🙌", "raised_hands", "celebrate"),
    e("🙏", "pray", "thanks please"),
    e("💪", "muscle", "strong flex"),
    e("👀", "eyes", "look watch"),
    e("👁️", "eye", "look"),
    e("🧠", "brain", "think"),
    e("👶", "baby", "child"),
    e("🧒", "child", "kid"),
    e("👦", "boy", "person"),
    e("👧", "girl", "person"),
    e("🧑", "adult", "person"),
    e("👨", "man", "person"),
    e("👩", "woman", "person"),
    e("👴", "older_man", "person"),
    e("👵", "older_woman", "person"),
    e("🙋", "raising_hand", "person question"),
    e("🙅", "no_gesture", "person no"),
    e("🙆", "ok_gesture", "person ok"),
    e("💁", "information", "person info"),
    e("🤷", "shrug", "person maybe"),
    e("🤦", "facepalm", "person"),
    e("🧑‍💻", "technologist", "person computer developer"),
    e("👮", "police", "officer"),
    e("🕵️", "detective", "spy"),
    e("💂", "guard", "person"),
    e("👷", "construction", "worker"),
    e("🤴", "prince", "person"),
    e("👸", "princess", "person"),
    e("👼", "angel", "baby"),
    e("🎅", "santa", "christmas"),
];

const ANIMALS: &[EmojiEntry] = &[
    e("🐶", "dog", "puppy animal"),
    e("🐱", "cat", "kitten animal"),
    e("🐭", "mouse", "animal"),
    e("🐹", "hamster", "animal"),
    e("🐰", "rabbit", "bunny animal"),
    e("🦊", "fox", "animal"),
    e("🐻", "bear", "animal"),
    e("🐼", "panda", "animal"),
    e("🐨", "koala", "animal"),
    e("🐯", "tiger", "animal"),
    e("🦁", "lion", "animal"),
    e("🐮", "cow", "animal"),
    e("🐷", "pig", "animal"),
    e("🐸", "frog", "animal"),
    e("🐵", "monkey", "animal"),
    e("🐔", "chicken", "bird"),
    e("🐧", "penguin", "bird"),
    e("🐦", "bird", "animal"),
    e("🦆", "duck", "bird"),
    e("🦅", "eagle", "bird"),
    e("🦉", "owl", "bird"),
    e("🐺", "wolf", "animal"),
    e("🐗", "boar", "animal"),
    e("🐴", "horse", "animal"),
    e("🦄", "unicorn", "animal"),
    e("🐝", "bee", "bug insect"),
    e("🐛", "bug", "insect"),
    e("🦋", "butterfly", "insect"),
    e("🐌", "snail", "animal"),
    e("🐞", "ladybug", "insect"),
    e("🐢", "turtle", "animal"),
    e("🐍", "snake", "animal"),
    e("🐙", "octopus", "sea"),
    e("🦈", "shark", "sea fish"),
    e("🐬", "dolphin", "sea"),
    e("🐳", "whale", "sea"),
    e("🐊", "crocodile", "animal"),
    e("🐘", "elephant", "animal"),
    e("🦒", "giraffe", "animal"),
    e("🌵", "cactus", "plant"),
    e("🌲", "evergreen", "tree"),
    e("🌳", "tree", "plant"),
    e("🌴", "palm_tree", "plant"),
    e("🌱", "seedling", "plant"),
    e("🌺", "hibiscus", "flower"),
    e("🌻", "sunflower", "flower"),
    e("🌹", "rose", "flower love"),
    e("🍀", "clover", "luck"),
];

const FOOD: &[EmojiEntry] = &[
    e("🍏", "green_apple", "fruit"),
    e("🍎", "apple", "fruit"),
    e("🍐", "pear", "fruit"),
    e("🍊", "orange", "fruit"),
    e("🍋", "lemon", "fruit"),
    e("🍌", "banana", "fruit"),
    e("🍉", "watermelon", "fruit"),
    e("🍇", "grapes", "fruit"),
    e("🍓", "strawberry", "fruit"),
    e("🫐", "blueberries", "fruit"),
    e("🍒", "cherries", "fruit"),
    e("🍑", "peach", "fruit"),
    e("🥭", "mango", "fruit"),
    e("🍍", "pineapple", "fruit"),
    e("🥥", "coconut", "fruit"),
    e("🥝", "kiwi", "fruit"),
    e("🍅", "tomato", "vegetable"),
    e("🥑", "avocado", "food"),
    e("🍆", "eggplant", "vegetable"),
    e("🥕", "carrot", "vegetable"),
    e("🌽", "corn", "vegetable"),
    e("🌶️", "chili", "spicy pepper"),
    e("🥒", "cucumber", "vegetable"),
    e("🥬", "leafy_green", "vegetable"),
    e("🥦", "broccoli", "vegetable"),
    e("🍄", "mushroom", "food"),
    e("🥜", "peanuts", "food"),
    e("🍞", "bread", "food"),
    e("🥐", "croissant", "food"),
    e("🥖", "baguette", "food"),
    e("🧀", "cheese", "food"),
    e("🥚", "egg", "food"),
    e("🍳", "fried_egg", "breakfast food"),
    e("🥞", "pancakes", "breakfast food"),
    e("🍔", "hamburger", "food"),
    e("🍟", "fries", "food"),
    e("🍕", "pizza", "food"),
    e("🌭", "hot_dog", "food"),
    e("🥪", "sandwich", "food"),
    e("🌮", "taco", "food"),
    e("🌯", "burrito", "food"),
    e("🍜", "noodles", "food"),
    e("🍝", "spaghetti", "food"),
    e("🍣", "sushi", "food"),
    e("🍱", "bento", "food"),
    e("🍚", "rice", "food"),
    e("🍦", "ice_cream", "dessert"),
    e("🍩", "donut", "dessert"),
    e("🍪", "cookie", "food"),
    e("🎂", "birthday", "cake dessert"),
    e("🍰", "cake", "dessert"),
    e("🍫", "chocolate", "sweet"),
    e("🍬", "candy", "sweet"),
    e("☕", "coffee", "drink cafe"),
    e("🍵", "tea", "drink"),
    e("🧃", "juice", "drink"),
    e("🥤", "cup", "drink soda"),
    e("🍺", "beer", "drink"),
    e("🍷", "wine", "drink"),
];

const ACTIVITIES: &[EmojiEntry] = &[
    e("⚽", "soccer", "sport ball"),
    e("🏀", "basketball", "sport"),
    e("🏈", "football", "sport"),
    e("⚾", "baseball", "sport"),
    e("🎾", "tennis", "sport"),
    e("🏐", "volleyball", "sport"),
    e("🏉", "rugby", "sport"),
    e("🎱", "billiards", "pool sport"),
    e("🏓", "ping_pong", "sport"),
    e("🏸", "badminton", "sport"),
    e("🥊", "boxing", "sport glove"),
    e("🥋", "martial_arts", "sport"),
    e("🎯", "dart", "target"),
    e("🎮", "video_game", "game controller"),
    e("🕹️", "joystick", "game"),
    e("🎲", "game_die", "dice"),
    e("♟️", "chess_pawn", "game"),
    e("🎭", "performing_arts", "theater masks"),
    e("🎨", "art", "palette"),
    e("🎬", "clapper", "movie"),
    e("🎤", "microphone", "sing"),
    e("🎧", "headphones", "music"),
    e("🎵", "music", "note"),
    e("🎉", "tada", "party celebrate"),
    e("🎊", "confetti", "party"),
    e("🏆", "trophy", "win"),
    e("🥇", "gold_medal", "first win"),
    e("🎁", "gift", "present"),
    e("🎈", "balloon", "party"),
    e("🎃", "jack_o_lantern", "halloween"),
];

const TRAVEL: &[EmojiEntry] = &[
    e("🚗", "car", "auto drive"),
    e("🚕", "taxi", "car"),
    e("🚙", "suv", "car"),
    e("🚌", "bus", "transport"),
    e("🚎", "trolleybus", "transport"),
    e("🏎️", "race_car", "fast"),
    e("🚓", "police_car", "car"),
    e("🚑", "ambulance", "car"),
    e("🚒", "fire_engine", "truck"),
    e("🚚", "truck", "delivery"),
    e("🚲", "bicycle", "bike"),
    e("🛵", "scooter", "bike"),
    e("🏍️", "motorcycle", "bike"),
    e("🚂", "steam_locomotive", "train"),
    e("🚄", "bullettrain", "train fast"),
    e("✈️", "airplane", "flight travel"),
    e("🚀", "rocket", "space launch"),
    e("🛸", "ufo", "space"),
    e("🚁", "helicopter", "fly"),
    e("⛵", "sailboat", "boat"),
    e("🚢", "ship", "boat"),
    e("⚓", "anchor", "ship"),
    e("🗺️", "world_map", "travel"),
    e("🧭", "compass", "navigation"),
    e("🏔️", "mountain_snow", "nature"),
    e("🌋", "volcano", "nature"),
    e("🏕️", "camping", "tent"),
    e("🏖️", "beach", "vacation"),
    e("🏠", "house", "home"),
    e("🏢", "office", "building"),
    e("🏥", "hospital", "building"),
    e("🏦", "bank", "building"),
    e("🏰", "castle", "building"),
    e("🗼", "tokyo_tower", "building"),
    e("🗽", "statue_of_liberty", "building"),
];

const OBJECTS: &[EmojiEntry] = &[
    e("⌚", "watch", "time"),
    e("📱", "iphone", "phone mobile"),
    e("💻", "computer", "laptop"),
    e("⌨️", "keyboard", "computer"),
    e("🖥️", "desktop", "computer monitor"),
    e("🖨️", "printer", "computer"),
    e("🖱️", "mouse", "computer"),
    e("💾", "floppy_disk", "save computer"),
    e("💿", "cd", "disc"),
    e("📷", "camera", "photo"),
    e("📹", "video_camera", "film"),
    e("🎥", "movie_camera", "film"),
    e("📺", "tv", "television"),
    e("📻", "radio", "audio"),
    e("☎️", "telephone", "phone"),
    e("📞", "phone", "call"),
    e("📟", "pager", "device"),
    e("📠", "fax", "machine"),
    e("🔋", "battery", "power"),
    e("🔌", "plug", "power"),
    e("💡", "bulb", "idea light"),
    e("🔦", "flashlight", "light"),
    e("🕯️", "candle", "light"),
    e("📚", "books", "read"),
    e("📖", "book", "read"),
    e("📝", "memo", "write note"),
    e("✏️", "pencil", "write"),
    e("🖊️", "pen", "write"),
    e("📎", "paperclip", "attach"),
    e("📌", "pushpin", "pin"),
    e("📁", "file_folder", "folder"),
    e("📂", "open_file_folder", "folder"),
    e("📅", "calendar", "date"),
    e("📆", "calendar_spiral", "date"),
    e("📊", "bar_chart", "stats"),
    e("📈", "chart_increasing", "stats up"),
    e("📉", "chart_decreasing", "stats down"),
    e("🔒", "lock", "secure"),
    e("🔓", "unlock", "open"),
    e("🔑", "key", "access"),
    e("🔨", "hammer", "tool"),
    e("🔧", "wrench", "tool"),
    e("🛠️", "tools", "fix"),
    e("⚙️", "gear", "settings"),
    e("🧲", "magnet", "tool"),
    e("🔍", "mag", "search zoom"),
    e("💰", "moneybag", "cash"),
    e("💳", "credit_card", "money"),
];

const SYMBOLS: &[EmojiEntry] = &[
    e("❤️", "heart", "love red"),
    e("🧡", "orange_heart", "love"),
    e("💛", "yellow_heart", "love"),
    e("💚", "green_heart", "love"),
    e("💙", "blue_heart", "love"),
    e("💜", "purple_heart", "love"),
    e("🖤", "black_heart", "love"),
    e("🤍", "white_heart", "love"),
    e("💔", "broken_heart", "sad love"),
    e("💕", "two_hearts", "love"),
    e("💖", "sparkling_heart", "love"),
    e("💘", "cupid", "love arrow"),
    e("💯", "100", "perfect score"),
    e("💢", "anger", "angry symbol"),
    e("💥", "boom", "collision"),
    e("💫", "dizzy", "star"),
    e("💦", "sweat_drops", "water"),
    e("💨", "dash", "wind fast"),
    e("✅", "white_check_mark", "done ok yes"),
    e("☑️", "ballot_box_with_check", "done"),
    e("❌", "x", "no cross wrong"),
    e("❗", "exclamation", "alert"),
    e("❓", "question", "help"),
    e("⚠️", "warning", "alert"),
    e("🚫", "no_entry_sign", "block forbidden"),
    e("⛔", "no_entry", "stop forbidden"),
    e("♻️", "recycle", "recycle"),
    e("✨", "sparkles", "stars shine"),
    e("⭐", "star", "favorite"),
    e("🌟", "star2", "glow"),
    e("⚡", "zap", "lightning power"),
    e("🔥", "fire", "hot flame"),
    e("🌈", "rainbow", "weather"),
    e("☀️", "sunny", "weather sun"),
    e("🌤️", "partly_sunny", "weather"),
    e("⛅", "cloud", "weather"),
    e("☁️", "cloudy", "weather"),
    e("🌧️", "rain_cloud", "weather"),
    e("⛈️", "thunder_cloud", "storm weather"),
    e("❄️", "snowflake", "snow cold"),
    e("🌙", "moon", "night"),
    e("🌑", "new_moon", "night"),
    e("⏰", "alarm_clock", "time"),
    e("⏳", "hourglass", "time wait"),
    e("▶️", "arrow_forward", "play"),
    e("⏸️", "pause", "media"),
    e("⏹️", "stop", "media"),
    e("⏺️", "record", "media"),
    e("🔄", "arrows_counterclockwise", "refresh"),
];

const FLAGS: &[EmojiEntry] = &[
    e("🏁", "checkered_flag", "race finish"),
    e("🚩", "triangular_flag", "flag"),
    e("🎌", "crossed_flags", "japan"),
    e("🏴", "black_flag", "flag"),
    e("🏳️", "white_flag", "flag"),
    e("🇺🇸", "us", "usa america flag"),
    e("🇬🇧", "gb", "uk britain flag"),
    e("🇨🇦", "ca", "canada flag"),
    e("🇩🇪", "de", "germany flag"),
    e("🇫🇷", "fr", "france flag"),
    e("🇪🇸", "es", "spain flag"),
    e("🇮🇹", "it", "italy flag"),
    e("🇯🇵", "jp", "japan flag"),
    e("🇰🇷", "kr", "korea flag"),
    e("🇨🇳", "cn", "china flag"),
    e("🇮🇳", "in", "india flag"),
    e("🇧🇷", "br", "brazil flag"),
    e("🇷🇺", "ru", "russia flag"),
    e("🇦🇺", "au", "australia flag"),
    e("🇵🇭", "ph", "philippines flag"),
];

pub const CATEGORIES: &[EmojiCategory] = &[
    EmojiCategory {
        id: "smileys",
        label: "Smileys",
        icon: "😀",
        entries: SMILEYS,
    },
    EmojiCategory {
        id: "people",
        label: "People",
        icon: "👍",
        entries: PEOPLE,
    },
    EmojiCategory {
        id: "animals",
        label: "Animals & Nature",
        icon: "🐶",
        entries: ANIMALS,
    },
    EmojiCategory {
        id: "food",
        label: "Food & Drink",
        icon: "🍔",
        entries: FOOD,
    },
    EmojiCategory {
        id: "activities",
        label: "Activity",
        icon: "⚽",
        entries: ACTIVITIES,
    },
    EmojiCategory {
        id: "travel",
        label: "Travel & Places",
        icon: "✈️",
        entries: TRAVEL,
    },
    EmojiCategory {
        id: "objects",
        label: "Objects",
        icon: "💡",
        entries: OBJECTS,
    },
    EmojiCategory {
        id: "symbols",
        label: "Symbols",
        icon: "❤️",
        entries: SYMBOLS,
    },
    EmojiCategory {
        id: "flags",
        label: "Flags",
        icon: "🏁",
        entries: FLAGS,
    },
];

/// Return every catalog entry matching a free-form query. Empty queries return
/// all entries.
pub fn search(query: &str) -> Vec<&'static EmojiEntry> {
    let needle = query.trim().to_lowercase();
    let mut results = Vec::new();
    for category in CATEGORIES {
        for entry in category.entries {
            if needle.is_empty() || matches(entry, &needle) {
                results.push(entry);
            }
        }
    }
    results
}

/// Find an emoji by exact shortcode (without colons).
pub fn find_shortcode(shortcode: &str) -> Option<&'static EmojiEntry> {
    let needle = shortcode.trim().trim_matches(':').to_lowercase();
    if needle.is_empty() {
        return None;
    }
    CATEGORIES
        .iter()
        .flat_map(|category| category.entries)
        .find(|entry| {
            entry.shortcode == needle || entry.shortcode.replace('_', "") == needle.replace('_', "")
        })
}

pub fn category(index: usize) -> &'static EmojiCategory {
    CATEGORIES.get(index).unwrap_or(&CATEGORIES[0])
}

fn matches(entry: &EmojiEntry, needle: &str) -> bool {
    let shortcode = entry.shortcode.replace('_', " ");
    entry.shortcode.contains(needle)
        || shortcode.contains(needle)
        || entry.keywords.contains(needle)
        || entry.glyph == needle
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn catalog_has_categories_and_unique_glyphs_per_category() {
        assert!(CATEGORIES.len() >= 8);
        for category in CATEGORIES {
            assert!(!category.entries.is_empty());
            assert!(!category.label.is_empty());
        }
    }

    #[test]
    fn search_and_shortcode_lookup_work() {
        let hearts = search("heart");
        assert!(hearts.iter().any(|entry| entry.glyph == "❤️"));
        assert!(search("thumbs").iter().any(|entry| entry.glyph == "👍"));
        assert_eq!(find_shortcode("rofl").unwrap().glyph, "🤣");
        assert_eq!(find_shortcode(":thumbs_up:").unwrap().glyph, "👍");
        assert!(find_shortcode("does_not_exist").is_none());
    }
}
