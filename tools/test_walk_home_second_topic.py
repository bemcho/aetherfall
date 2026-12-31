"""Run walk_home_second_topic.sh with a fake walker. No test starts the game."""

import unittest

from test_walk_home_call import WalkStandIn


LONG, SALT, QUIET, TABLES = (f"home-second-{run}" for run in ("long", "salt", "quiet", "tables"))


def answered(topic, manner):
    return f'Home 961: TrialChosen {{ discovery: "{topic}", manner: {manner}, by_default: false }}'


def months():
    """What the walk needs from the log of each of its four runs."""
    filed = "Home 2341: TenderFiled { faction: Tidewardens, area: Science, by_keepers: false }"
    asked = 'Home 5520: PromptOpened(QuietSay { discovery: "PLA-2d" })'
    named = 'Home 5521: QuietSayNamed { discovery: "PLA-2d", area: War }'
    return {
        LONG: ['Research { discovery: "PLA-2c" }', answered("PLA-2c", "Open"),
               "Home 2340: TrustMoved { faction: Ironcrown, delta: 1 }"],
        SALT: ['Research { discovery: "PLA-2d" }', answered("PLA-2d", "Closed"), filed],
        QUIET: ["Home 3601: loaded a save", answered("PLA-2d", "Open"), asked, named],
        TABLES: [answered("PLA-2c", "Closed"), 'UseBuilt { use_id: "PLA-2c.Science" }',
                 answered("PLA-2d", "Closed"), asked, named, "Home 5580 hash 0123456789abcdef"],
    }


class SecondTopicWalk(unittest.TestCase):
    def setUp(self):
        self.stand_in = WalkStandIn("walk_home_second_topic.sh")
        self.addCleanup(self.stand_in.close)
        self.stand_in.write("data/home/saves/say_people_win.ron", "a save")

    def assert_refused(self, done):
        """The walk itself found the fault, not a broken stand-in."""
        self.assertEqual(done.returncode, 1)
        self.assertIn("home-second-topic: no line containing", done.stderr)

    def test_the_four_months_pass_and_each_trial_is_answered_by_its_arrow(self):
        done = self.stand_in.run(months())
        self.assertEqual(done.returncode, 0, done.stderr)
        arrows = {LONG: [("PLA-2c", "Left")], SALT: [("PLA-2d", "Right")], QUIET: [("PLA-2d", "Left")],
                  TABLES: [("PLA-2c", "Right"), ("PLA-2d", "Right")]}
        for tag, answers in arrows.items():
            steps = self.stand_in.steps(tag).split()
            for topic, arrow in answers:
                with self.subTest(tag=tag, topic=topic):
                    shown = steps.index(f"shot:trial-{topic}")
                    self.assertEqual(steps[shown + 1], f"key:{arrow}:0.1")
            pictures = [step for step in steps if step.startswith("shot:")]
            self.assertEqual(len(pictures), len(set(pictures)), "each picture has its own name")

    def test_a_trial_that_nobody_answered_fails_its_run(self):
        for tag, lines in months().items():
            for answer in (line for line in lines if "TrialChosen" in line):
                with self.subTest(tag=tag, answer=answer):
                    plan = months()
                    plan[tag] = [line.replace("by_default: false", "by_default: true")
                                 if line == answer else line for line in lines]
                    self.assert_refused(self.stand_in.run(plan))

    def test_an_open_trial_without_its_trust_fails(self):
        plan = months()
        plan[LONG] = [line for line in plan[LONG] if "TrustMoved" not in line]
        self.assert_refused(self.stand_in.run(plan))


if __name__ == "__main__":
    unittest.main()
