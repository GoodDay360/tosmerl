# Khmer copy review notes

These are draft natural-Khmer UI phrases used in `src/i18n/locales/km.json`. Native/operator review is requested before release. Technical/product names (TosMerl, Simkl, frameXTV, YouTube, Vimeo, API, HTTP methods, scopes, IDs) stay in Latin script.

## Phrase choices to confirm

| English                                 | Draft Khmer                                   | Notes                                                                                                                |
| --------------------------------------- | --------------------------------------------- | -------------------------------------------------------------------------------------------------------------------- |
| Where to watch                          | មើលនៅឯណា                                      | Short fallback heading; alternatives: មើលតាមណា / មើលនៅទីណា                                                            |
| Not available                           | មិនមានតើសម្រាប់                                  | Used for no provider/library copy; check tone and length on buttons                                                  |
| Continue watching                       | បន្តមើល                                        | Standard streaming phrasing; confirm                                                                                 |
| Mark as watched                         | សម្គាល់ថាបានមើលរួច                               | Long on small buttons; alternative: ចាត់ទុកថាបានមើលហើយ                                                                 |
| Trending on Simkl                       | កំពុងពេញនិយមនៅលើ Simkl                           | Check for natural phrasing in section titles                                                                         |
| Recommended for you                     | សម្រាប់អ្នក                                      | Literal "for you"; alternatives: ណែនាំសម្រាប់អ្នក / សម្រាប់អ្នកមើល                                                          |
| Favorites                               | ចំណព្វ                                          | Short; check whether ចំណព្វចិត្ត is preferred in context                                                                 |
| Categories                              | ប្រភេទ                                         | Same word used for genres ("ប្រភេទរឿង") and favorite categories; confirm whether to use ក្រុម or ប្រភេទសម្រាប់ category UI |
| Default (category)                      | លំនាំដើម                                        | Confirm within category labels                                                                                       |
| Uncategorized                           | មិនដាក់ប្រភេទ                                    | Confirm as a filter label                                                                                            |
| API access                              | ការចូលប្រើ API                                  | Confirm for nav/settings                                                                                             |
| API access is disabled                  | ការចូលប្រើ API ត្រូវបានបិទ                         | Check passive voice preference                                                                                       |
| Ask an admin to enable API access       | សូមស្នើឱ្យអ្នកគ្រប់គ្រងបើកការចូលប្រើ API មុននឹងបង្កើតថូខឹន។ | Confirm informal/formal register                                                                                     |
| Token                                   | ថូខឹន                                           | Transliteration; alternative: សញ្ញាសម្ងាត់ / ថូខិន                                                                        |
| Revoke (token)                          | ដកហូត                                          | Confirm for buttons/dialogs                                                                                          |
| Scopes                                  | សិទ្ធិ                                           | Literal "rights"; alternative: វិសាលភាព                                                                               |
| Trending                                | កំពុងពេញនិយម                                     | Confirm section headings                                                                                             |
| Airing today / tomorrow                 | ចាក់ថ្ងៃនេះ / ចាក់ថ្ងៃស្អែក                        | Confirm verb for broadcast/streaming                                                                                 |
| Trailers                                | ឈុតខ្លីៗ                                         | Common phrase; confirm                                                                                               |
| Episode                                 | វគ្គ                                           | Standard                                                                                                             |
| Season                                  | រដូវ                                           | Standard for series; confirm in "រដូវទី {season}"                                                                      |
| Play / Pause                            | ចាក់ / ផ្អាក                                    | Confirm play label for buttons                                                                                       |
| Watch now                               | មើលឥឡូវនេះ                                     | Standard                                                                                                             |
| Resume at {time}                        | បន្តនៅ {time}                                  | Confirm for player notice                                                                                            |
| Night (up-next icon label)              | យប់ (not rendered as text)                     | Icon decorative                                                                                                      |
| Statistic labels (cache hit rate, etc.) | អត្រាត្រូវ cache / ធាតុក្នុងអង្គចងចាំ                 | Technical admin copy; confirm mixing English "cache" vs transliteration                                              |
| Resume S{season}: Ep. {episode}         | បន្ត រដូវទី {season}: វគ្គទី {episode}             | Long on the hero CTA pill; confirm abbreviation style for season/episode                                             |
| Resume (movie)                          | បន្តមើល                                        | Confirm short CTA label vs "បន្ត"                                                                                     |
| Play from beginning                     | ចាក់ពីដើម                                       | Confirm "ចាក់" vs "មើល" for playback actions                                                                          |
| More episodes                           | វគ្គបន្ថែម                                      | Confirm for the hero link with layers icon                                                                           |
| {count} episodes                        | {count} វគ្គ                                   | Confirm plural-less form in the hero meta line                                                                       |
| Copy link / Link copied                 | ចម្លងតំណ / បានចម្លងតំណ                            | Confirm tone for quiet icon tooltip and snackbar                                                                     |
| Cast / Director                         | តួសម្តែង / អ្នកដឹកនាំ                              | Rendered only when Simkl/API data includes credits; confirm credits terms                                            |

## Typography and layout checks

- `html[lang="km"]` sets `line-height: 1.75` and zero letter-spacing; Vuetify button/heading uppercase and letter-spacing are overridden in `src/styles/layers.css`.
- Numbers, dates and percentages use `km-KH-u-nu-latn` so Western digits (0–9) appear in both languages.
- Confirm longer Khmer strings at 320–390px widths: buttons in the hero, player toolbar, admin dialogs and API token cards wrap instead of clipping.
- Vuetify 4.4.1 ships a complete `km` locale (141 keys matching `en`), so no missing Vuetify translation keys remain.
