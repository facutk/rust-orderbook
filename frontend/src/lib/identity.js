import {
  adjectives,
  animals,
  uniqueNamesGenerator,
} from 'unique-names-generator';

export function generateRandomEmail() {
  const handle = uniqueNamesGenerator({
    dictionaries: [adjectives, animals],
    separator: '.',
    style: 'lowerCase',
  });
  const number = Math.floor(Math.random() * 90) + 10;
  return `${handle}${number}@example.com`;
}
