/**
 * Copyright 2026 Google LLC
 *
 * Licensed under the Apache License, Version 2.0 (the "License");
 * you may not use this file except in compliance with the License.
 * You may obtain a copy of the License at
 *
 *     http://www.apache.org/licenses/LICENSE-2.0
 *
 * Unless required by applicable law or agreed to in writing, software
 * distributed under the License is distributed on an "AS IS" BASIS,
 * WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
 * See the License for the specific language governing permissions and
 * limitations under the License.
 */

import {decodeArgs, encodeState, normalizeNames, storeValue} from './core';

describe('storeValue', () => {
  it('writes strings as is and other values as JSON text', () => {
    expect(storeValue('3')).toBe('3');
    expect(storeValue(3)).toBe('3');
    expect(storeValue(true)).toBe('true');
    expect(storeValue(null)).toBe('null');
    expect(storeValue([1, 'a'])).toBe('[1,"a"]');
    expect(storeValue({a: {b: 1}})).toBe('{"a":{"b":1}}');
  });
});

describe('encodeState', () => {
  it('encodes no state as an empty object', () => {
    expect(encodeState(undefined)).toBe('{}');
    expect(encodeState({})).toBe('{}');
  });

  it('sorts keys so equal states encode the same', () => {
    expect(encodeState({b: 1, a: 'x'})).toBe(encodeState({a: 'x', b: 1}));
    expect(encodeState({b: 1, a: 'x'})).toBe('{"a":"x","b":"1"}');
  });

  it('leaves out undefined values', () => {
    expect(encodeState({a: undefined, b: 2})).toBe('{"b":"2"}');
  });

  it('round-trips through JSON as a string-to-string object', () => {
    const decoded = JSON.parse(encodeState({cart: {count: 2}, name: 'Ada'}));
    expect(decoded).toEqual({cart: '{"count":2}', name: 'Ada'});
  });
});

describe('decodeArgs', () => {
  it('decodes string arguments', () => {
    expect(decodeArgs('{"code":"SAVE10"}')).toEqual({code: 'SAVE10'});
  });

  it('keeps non-string values as JSON text', () => {
    expect(decodeArgs('{"n":2,"o":{"a":1}}')).toEqual({n: '2', o: '{"a":1}'});
  });

  it('decodes malformed input to no arguments', () => {
    expect(decodeArgs('')).toEqual({});
    expect(decodeArgs('not json')).toEqual({});
    expect(decodeArgs('[1,2]')).toEqual({});
    expect(decodeArgs('null')).toEqual({});
  });
});

describe('normalizeNames', () => {
  it('sorts, de-duplicates, and drops empty names', () => {
    expect(normalizeNames(['b', 'a', 'b', ''])).toEqual(['a', 'b']);
    expect(normalizeNames(undefined)).toEqual([]);
  });
});
