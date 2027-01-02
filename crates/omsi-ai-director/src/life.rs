//! What two neighbours tell each other about their lives, and how they worry together when
//! something is wrong. The lines alternate between the two, the first one begins.

use crate::script::{pick, stop, work};
use omsi_sim::people::talk::{Scene, Speaker};
use omsi_sim::people::talk_facts::Worry;

#[derive(Clone, Copy, PartialEq)]
enum Who {
    Anybody,
    Young,
    /// Old enough to work.
    Adult,
    Old,
}

impl Who {
    fn is(self, s: &Speaker) -> bool {
        match self {
            Who::Anybody => true,
            Who::Young => s.age < 20.0,
            Who::Adult => (20.0..65.0).contains(&s.age),
            Who::Old => s.age >= 65.0,
        }
    }
}

use Who::{Adult, Anybody, Old, Young};

/// Who begins, who answers, and what they say.
const TALKS: &[(Who, Who, [&str; 4])] = &[
    (
        Adult,
        Adult,
        [
            "I work as {work}, and this week was really exhausting.",
            "I believe you. I work as {their work}, I know that feeling.",
            "Do you at least have a few days off soon?",
            "Yes, finally! I am going to sleep late every day.",
        ],
    ),
    (
        Adult,
        Anybody,
        [
            "Today is my first day in my new job. I am so nervous!",
            "Oh, congratulations! Everybody is nervous on the first day.",
            "I hope that my new colleagues are nice.",
            "They surely are. Just be yourself, it will go well!",
        ],
    ),
    (
        Anybody,
        Anybody,
        [
            "My {kin} is getting married in the summer, and I still have nothing to wear!",
            "How lovely! Is it going to be a big party?",
            "More than a hundred guests. My mother has been crying with joy for weeks.",
            "Mothers are like that. Enjoy every moment of it!",
        ],
    ),
    (
        Anybody,
        Anybody,
        [
            "My {pet} woke me up at five this morning. I am so tired.",
            "My cat does that too! But I can never be angry with her.",
            "Yes, one look, and I forgive everything. What is the name of your cat?",
            "My cat is called Luna. She is ten years old and still plays like a kitten.",
        ],
    ),
    (
        Anybody,
        Anybody,
        [
            "I have no idea what to cook tonight.",
            "Make {dish}! It is quick, and everybody likes it.",
            "Good idea! My {kin} is coming to dinner too.",
            "Then cook a little more. It tastes even better the next day.",
        ],
    ),
    (
        Anybody,
        Anybody,
        [
            "At the weekend I am going to {place} with my {kin}. I am looking forward to it so much!",
            "You are lucky! I have not been away for months.",
            "You should do it too, even for one day. It does you good.",
            "You are right. I am going to ask my {their kin} this evening.",
        ],
    ),
    (
        Anybody,
        Anybody,
        [
            "I have started to {hobby}. I am terrible at it!",
            "That is normal when you learn something new. Do you enjoy it?",
            "Very much! Only my neighbours suffer a little.",
            "They will survive it. Do not give up!",
        ],
    ),
    (
        Adult,
        Adult,
        [
            "My washing machine has broken down again. The third time this year!",
            "Oh no! Mine lasted for twenty years. They do not make them like that any more.",
            "That is what my {kin} says too. And everything has become so expensive.",
            "Yes, one has to count every penny. I could lend you the number of a good repairman.",
        ],
    ),
    (
        Adult,
        Adult,
        [
            "My son has learned to ride a bicycle. I was more afraid than he was!",
            "I remember that well. Mine is already taller than I am.",
            "They grow up so fast. Sometimes I wish that time would stand still.",
            "Me too. But every age has its beautiful sides.",
        ],
    ),
    (
        Adult,
        Anybody,
        [
            "We have been looking for a new flat for months. It is hopeless.",
            "I know. My {their kin} was looking for a whole year and then found a beautiful flat.",
            "That gives me hope. With the baby we really need more room.",
            "A baby? How wonderful! I wish you good luck.",
        ],
    ),
    (
        Anybody,
        Anybody,
        [
            "My {kin} is in hospital. I am on my way to get a few things for the visit.",
            "Oh, I am sorry to hear that. Is it serious?",
            "No, thank goodness, only the knee. But one worries all the same.",
            "Of course. I hope that everything goes well!",
        ],
    ),
    (
        Anybody,
        Anybody,
        [
            "I slept so badly. My neighbours were having a party until three.",
            "Poor you! Did you say something to them?",
            "No, I am too polite. And the music was not even bad.",
            "Next time just go and join them!",
        ],
    ),
    (
        Anybody,
        Anybody,
        [
            "You look happy today! Is there good news?",
            "Yes! My {their kin} is coming to visit. We have not seen each other for two years.",
            "Oh, that is wonderful! Are you going to pick them up?",
            "Yes, and I have already baked a cake.",
        ],
    ),
    (
        Anybody,
        Anybody,
        [
            "I am reading such an exciting book that I almost missed the bus.",
            "I know that! What is it about?",
            "A detective story. I think that it was the gardener.",
            "It is always the gardener! Do tell me when you know.",
        ],
    ),
    (
        Young,
        Anybody,
        [
            "We have a maths test today, and I have not learned enough.",
            "Oh dear! I was never good at maths either.",
            "My parents are going to be angry if it goes wrong.",
            "One bad mark is not the end of the world. You can do it!",
        ],
    ),
    (
        Young,
        Young,
        [
            "Our teacher gives us homework even for the weekend!",
            "Ours too! When are we supposed to have fun?",
            "Do you want to play football afterwards?",
            "Sure! If my mother lets me.",
        ],
    ),
    (
        Young,
        Anybody,
        [
            "It is my birthday soon. I wish for a {pet}!",
            "How nice! What do your parents say about it?",
            "They say that I have to look after it myself.",
            "They are right. But it will be your best friend.",
        ],
    ),
    (
        Old,
        Anybody,
        [
            "My grandchildren are coming on Sunday. I have been baking since yesterday.",
            "How lovely! How many do you have?",
            "Three, and they eat like ten! The house is so quiet when they leave.",
            "They are lucky to have you.",
        ],
    ),
    (
        Old,
        Anybody,
        [
            "My knees do not want to any more. The stairs take me longer every year.",
            "I am sorry. Is there somebody who helps you with the shopping?",
            "My neighbour does, a very kind soul. Otherwise I manage quite well.",
            "That is good to hear. Tell me if I can help you when we get off.",
        ],
    ),
    (
        Old,
        Old,
        [
            "I have been taking this bus for thirty years. How everything has changed!",
            "Yes, I remember when there was nothing but fields here.",
            "I met my better half on a bus like this one, can you imagine?",
            "How romantic! People still talked to each other then.",
        ],
    ),
    (
        Anybody,
        Old,
        [
            "Excuse me, is that seat comfortable enough for you?",
            "Yes, thank you, how kind of you! One does not hear that often.",
            "My grandmother always says that one should look after each other.",
            "She is a wise woman. Give her my regards!",
        ],
    ),
];

const KIN: &[&str] = &["sister", "brother", "cousin", "best friend", "aunt"];
const PETS: &[&str] = &["dog", "cat", "dog"];
const DISHES: &[&str] = &[
    "a vegetable soup",
    "pancakes",
    "potato salad",
    "pasta with tomatoes",
];
const PLACES: &[&str] = &["the sea", "the mountains", "the lake", "the country"];
const HOBBIES: &[&str] = &[
    "play the guitar",
    "play the trumpet",
    "sing in a choir",
    "play the piano",
];

/// A conversation about their lives; `turn` goes through the subjects that suit the two.
pub fn of_their_lives(scene: &Scene, turn: usize) -> Vec<String> {
    let [a, b, ..] = &scene.speakers[..] else {
        return Vec::new();
    };
    let fits = |t: &&(Who, Who, [&str; 4])| t.0.is(a) && t.1.is(b);
    let talks: Vec<_> = TALKS.iter().filter(fits).collect();
    let (_, _, lines) = talks[turn % talks.len()];
    let round = turn as u32;
    let with = [
        ("{work}", work(a)),
        ("{their work}", work(b)),
        ("{kin}", pick(KIN, a.id, 11)),
        ("{their kin}", pick(KIN, b.id, 11)),
        ("{pet}", pick(PETS, a.id, 12)),
        ("{dish}", pick(DISHES, b.id.wrapping_add(round), 13)),
        ("{place}", pick(PLACES, a.id.wrapping_add(round), 14)),
        ("{hobby}", pick(HOBBIES, a.id, 15)),
    ];
    let said = |line: &&str| {
        let fill = |line: String, (name, is): &(&str, &str)| line.replace(name, is);
        with.iter().fold(line.to_string(), fill)
    };
    lines.iter().map(said).collect()
}

/// What they say to each other when `worry` is on their minds.
pub fn of_a_worry(scene: &Scene, worry: Worry) -> Vec<String> {
    let ride = &scene.ride;
    let next = ride.coming.first().map(|n| stop(n));
    let next = next.unwrap_or_else(|| "the next stop".into());
    let past = ride.went_past.as_deref().map(stop);
    let past = past.unwrap_or_else(|| "a stop".into());
    let minutes = match worry {
        Worry::Stuck => (ride.stands / 60).max(2),
        _ => ride.late,
    };
    let lines = match worry {
        Worry::Fall => [
            "Oh no, did you see that? Somebody has fallen!",
            "How awful! I hope that they are not hurt.",
            "Should we help them up? Or tell the driver?",
            "Let us see whether they can get up. Hold on tight yourself, please!",
        ],
        Worry::WentPast => [
            "Wait, did we not just go past {past}? Somebody wanted to get off there!",
            "Yes, I saw it too. I feel sorry for them!",
            "I hope that the driver has noticed and stops soon.",
            "I hope so too. Now I am going to watch out for my own stop.",
        ],
        Worry::Astray => [
            "Is this the right way? I think that we are getting further away from {next}.",
            "I was just wondering about that too. That is strange.",
            "I hope that the driver knows the way. I am getting a little worried.",
            "Perhaps it is a diversion. Let us wait a moment, and then we ask.",
        ],
        Worry::Stuck => [
            "We have not moved for {n} minutes. I hope that nothing bad has happened.",
            "Perhaps there was an accident ahead. I cannot see anything from here.",
            "I am worried that I will be late. Somebody is waiting for me.",
            "They will understand, it is not your fault. It surely goes on soon.",
        ],
        Worry::Driving => [
            "Oh, did you feel that? My heart is still racing!",
            "Mine too! Are you all right?",
            "Yes, thank you. I hope that the driver is feeling well.",
            "I hope so too. Let us hold on tight, just in case.",
        ],
        Worry::Late => [
            "The bus is already {n} minutes late. I am worried that I will miss my appointment.",
            "Oh dear. Is it something important?",
            "Yes, quite important. I have been waiting for it for weeks.",
            "Then I hope that the bus is faster from now on!",
        ],
        Worry::Cold => [
            "It is freezing in here. Are you cold too?",
            "Yes, I can hardly feel my fingers. I hope that nobody falls ill.",
            "Perhaps the heating has broken down.",
            "Perhaps the driver does not know. Somebody should say something.",
        ],
        Worry::Hot => [
            "It is so hot in here, I am not feeling very well.",
            "You do look pale. Would you like a sip of water?",
            "That is very kind, thank you. Some fresh air would help.",
            "Let us ask the driver to let some air in.",
        ],
        Worry::Loud => [
            "That person over there is so loud. I do not feel at ease.",
            "Neither do I. Just do not look, and stay here with me.",
            "Thank you. I am glad that I am not alone.",
            "The driver has surely heard it too and will do something.",
        ],
    };
    let fill = |line: &str| {
        line.replace("{next}", &next)
            .replace("{past}", &past)
            .replace("{n}", &minutes.to_string())
    };
    lines.iter().map(|line| fill(line)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::script::tests::{scene, speaker};
    use omsi_sim::people::talk_facts::Whereabouts::Seated;

    fn two(ages: [f32; 2]) -> Scene {
        let mut s = scene(Seated);
        s.speakers.push(speaker(Seated));
        for (k, age) in ages.into_iter().enumerate() {
            (s.speakers[k].id, s.speakers[k].age) = (k as u32 + 5, age);
        }
        s
    }

    #[test]
    fn neighbours_tell_each_other_about_lives_that_suit_their_age() {
        for (ages, never) in [
            ([12.0, 15.0], ["I work as", "grandchildren"]),
            ([40.0, 30.0], ["maths test", "grandchildren"]),
            ([70.0, 75.0], ["maths test", "I work as"]),
        ] {
            let s = two(ages);
            let all: Vec<String> = (0..40).flat_map(|k| of_their_lives(&s, k)).collect();
            let different: std::collections::HashSet<_> = all.iter().collect();
            assert!(different.len() >= 40, "{}", different.len());
            for line in &all {
                assert!(!line.contains(['{', '}']), "{line}");
                assert!(
                    !line.contains(never[0]) && !line.contains(never[1]),
                    "{line}"
                );
                assert!(!line.contains("stop"), "{line}");
            }
        }
    }

    #[test]
    fn a_worry_names_what_is_wrong() {
        let mut s = two([40.0, 30.0]);
        (s.ride.stands, s.ride.late) = (190, 12);
        s.ride.went_past = Some("Rathaus".into());
        for (worry, part) in [
            (Worry::Fall, "has fallen"),
            (Worry::WentPast, "go past Rathaus?"),
            (Worry::Astray, "further away from Siegener Str."),
            (Worry::Stuck, "not moved for 3 minutes"),
            (Worry::Late, "12 minutes late"),
        ] {
            let lines = of_a_worry(&s, worry);
            assert!(lines[0].contains(part), "{}", lines[0]);
            assert!(lines.iter().all(|l| !l.contains(['{', '}'])));
        }
    }
}
