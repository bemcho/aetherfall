# Cut 0 Tally contact sheet judging protocol

1. **Judges.** The owner and two others who have seen neither the generator's
   code nor `key.txt` judge independently.
2. **Viewing.** Open each PNG at 100% in an image viewer, with no zoom. Open
   `quiz_64.png` and `castings_64.png` first, before `index.html` or any other
   sheet file. Record both sets of answers before opening any other sheet file.
3. **Question 1. Read field, tier and kind at 64 px.** Number the 23 cells in
   `quiz_64.png` from the top left, left to right and row by row. For each cell,
   write one of the six fields, the tier as a number and the kind as Real,
   Relic, Story or Braid. Use the stem's field for a Braid. Give each judge the
   following outline and rim descriptions on their answer sheet, in words only.

   | Field | Outline |
   |---|---|
   | Engineering | Square with four chamfered corners |
   | Materials | Regular hexagon with a flat side to the front |
   | Physics | Circle |
   | Computation | Stair-stepped disc made of square cells |
   | Biology | Five-lobed rosette with one lobe to the front |
   | Planetary science | Ellipse, longer front to back |

   | Kind | Rim |
   |---|---|
   | Real | Smooth |
   | Relic | 24 scallops |
   | Story | Smooth rim with two square notches on each front side and a notch at the back |
   | Braid | Knurled on both halves |

4. **Question 2. Tell the castings apart at 64 px.** Number the seven cells in
   `castings_64.png` from left to right. Name the two cells that show the same
   casting. List every other pair you could not tell apart by its cell numbers.
5. **Question 3. Tell a Braid of two Real cards from a Real Tally at a glance.**
   Use the answers to Question 1. The judge passes if they called the
   `sheet:braid-rr` cell Braid and called no Real cell Braid.
6. **Check crown counts and lettering at 128 and 512 px.** Open `reals_*.png`
   and `braids_*.png` at those sizes, and open `print_preview_512.png`. In the
   Real grids, the fields run from top to bottom in the outline table's order,
   and tiers 2, 3 and 4 run left to right. On the answer sheet, record the crown
   count, the number of steps and whether the back-tread word and serial are
   readable at 512 px for each of the six Real cards below. These observations
   check the rendered count limits in ADD L664.

   | Card | Crown feature to count |
   |---|---|
   | `sheet:eng-2` | Spokes |
   | `sheet:eng-3` | Spokes |
   | `sheet:mat-4` | Sloping faces around the flat top |
   | `sheet:bio-2` | Raised arms |
   | `sheet:bio-4` | Raised arms |
   | `sheet:pla-2` | Bands |

7. **Score each judge.** After collecting the answers, use `key.txt` and write
   one row per judge in the [results record](tally-sheet-results.md). Record
   field right N/23, tier right N/23, kind right N/23, repeat found yes or no,
   pairs the judge could not tell apart, Braid question pass or fail, and counts
   right N/6. The first field in a Braid's `+`-joined field label is its stem's
   field. A count is right when both the crown count and step count are right.
   The six cards above have crown counts of 5, 6, 6, 3, 5 and 5 in that order.
   The quiz key gives their tiers, which are their step counts.
8. **Stop rule (ADD L951, D15).** If the owner misreads the kind of any cell or
   does not find the repeated casting, the token changes before M21. The owner
   may overrule with a reason written in the results file.
9. **Distinctness thresholds (ADD L851).** Match numbered cells to the named
   casting tiles under `tokens/` after the blind answers are recorded. From
   `distances.txt`, the near-twin threshold is the largest total distance among
   casting pairs any judge could not tell apart. If every pair was told apart,
   use half the smallest casting-pair distance. The owner records the threshold
   and the Real-and-Real Braid's `NEARER_A_REAL` flag in the results file.
10. **Owner calls.** In the results file, record whether C11 (a Tally on every
    card and visible kinship between castings of one paper) and C13 (what
    encodes field, tier, kind, tags and areas) are confirmed or changed, and
    what to change. Record whether C15's eight-character Crockford base-32
    serial form stands.
