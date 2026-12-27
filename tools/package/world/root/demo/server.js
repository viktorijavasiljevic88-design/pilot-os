// Nje server i vogel per Pilot OS. Numeron vizitoret.
// Numri eshte vetem ne kujtesen e ketij programi, ne asnje skedar.
const express = require('express');
const app = express();
let vizitore = 0;

app.get('/', (kerkesa, pergjigja) => pergjigja.send(`vizitori ${++vizitore}\n`));

app.listen(3000, (gabim) => {
  if (gabim) throw gabim;
  console.log('gati: http://localhost:3000');
});
