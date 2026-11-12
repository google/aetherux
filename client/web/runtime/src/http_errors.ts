// Copyright 2026 Google LLC
//
// Licensed under the Apache License, Version 2.0 (the "License");
// you may not use this file except in compliance with the License.
// You may obtain a copy of the License at
//
//     http://www.apache.org/licenses/LICENSE-2.0
//
// Unless required by applicable law or agreed to in writing, software
// distributed under the License is distributed on an "AS IS" BASIS,
// WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
// See the License for the specific language governing permissions and
// limitations under the License.

/**
 * @fileoverview Canonical action-error messages (STATE_SEMANTICS §5).
 *
 * The web copy of `common/src/http_errors.rs`. Android and iOS read the Rust
 * table through the core; `client/web/ssr` checks REASON_PHRASES against it
 * entry for entry, so edit both together.
 *
 * - A non-2xx response gives `HTTP <status> <phrase>` and `<key>_status =
 *   <status>`. The phrase comes from this table, never from `statusText`,
 *   which is empty over HTTP/2.
 * - A failure before any response gives `Network error: <kind>` and
 *   `<key>_status = 0`.
 * - The message never contains the URL or the body; those go to the console.
 */

/** IANA HTTP status codes with a reason phrase, sorted by code. */
export const REASON_PHRASES: ReadonlyArray<readonly [number, string]> = [
  [100, 'Continue'],
  [101, 'Switching Protocols'],
  [102, 'Processing'],
  [103, 'Early Hints'],
  [200, 'OK'],
  [201, 'Created'],
  [202, 'Accepted'],
  [203, 'Non-Authoritative Information'],
  [204, 'No Content'],
  [205, 'Reset Content'],
  [206, 'Partial Content'],
  [207, 'Multi-Status'],
  [208, 'Already Reported'],
  [226, 'IM Used'],
  [300, 'Multiple Choices'],
  [301, 'Moved Permanently'],
  [302, 'Found'],
  [303, 'See Other'],
  [304, 'Not Modified'],
  [305, 'Use Proxy'],
  [307, 'Temporary Redirect'],
  [308, 'Permanent Redirect'],
  [400, 'Bad Request'],
  [401, 'Unauthorized'],
  [402, 'Payment Required'],
  [403, 'Forbidden'],
  [404, 'Not Found'],
  [405, 'Method Not Allowed'],
  [406, 'Not Acceptable'],
  [407, 'Proxy Authentication Required'],
  [408, 'Request Timeout'],
  [409, 'Conflict'],
  [410, 'Gone'],
  [411, 'Length Required'],
  [412, 'Precondition Failed'],
  [413, 'Content Too Large'],
  [414, 'URI Too Long'],
  [415, 'Unsupported Media Type'],
  [416, 'Range Not Satisfiable'],
  [417, 'Expectation Failed'],
  [421, 'Misdirected Request'],
  [422, 'Unprocessable Content'],
  [423, 'Locked'],
  [424, 'Failed Dependency'],
  [425, 'Too Early'],
  [426, 'Upgrade Required'],
  [428, 'Precondition Required'],
  [429, 'Too Many Requests'],
  [431, 'Request Header Fields Too Large'],
  [451, 'Unavailable For Legal Reasons'],
  [500, 'Internal Server Error'],
  [501, 'Not Implemented'],
  [502, 'Bad Gateway'],
  [503, 'Service Unavailable'],
  [504, 'Gateway Timeout'],
  [505, 'HTTP Version Not Supported'],
  [506, 'Variant Also Negotiates'],
  [507, 'Insufficient Storage'],
  [508, 'Loop Detected'],
  [510, 'Not Extended'],
  [511, 'Network Authentication Required'],
];

const PHRASES = new Map<number, string>(REASON_PHRASES);

/** Suffix of the state key holding the HTTP status of a failed action. */
export const ERROR_STATUS_SUFFIX = '_status';

export const INVALID_URL_MESSAGE = 'Invalid URL';
export const UNDECODABLE_BODY_MESSAGE = 'Undecodable response body';

/** `HTTP <status> <phrase>`, or `HTTP <status>` for an unregistered code. */
export function httpErrorMessage(status: number): string {
  const phrase = PHRASES.get(status);
  return phrase ? `HTTP ${status} ${phrase}` : `HTTP ${status}`;
}

/** The fixed set of reasons a request can fail before any response. */
export type NetworkErrorKind =
  | 'offline'
  | 'timeout'
  | 'dns'
  | 'tls'
  | 'aborted'
  | 'unknown';

/** `Network error: <kind>`. */
export function networkErrorMessage(kind: NetworkErrorKind): string {
  return `Network error: ${kind}`;
}

/**
 * Maps a rejected `fetch` onto a kind. Browsers report DNS, TLS and refused
 * connections all as `TypeError: Failed to fetch`, so those read `offline`
 * when the browser says it is offline and `unknown` otherwise.
 */
export function networkErrorKind(err: unknown): NetworkErrorKind {
  const name = (err as {name?: unknown} | null)?.name;
  if (name === 'TimeoutError') return 'timeout';
  if (name === 'AbortError') return 'aborted';
  if (typeof navigator !== 'undefined' && navigator.onLine === false)
    return 'offline';
  return 'unknown';
}

/** An `Error` for a non-2xx response, carrying the status for {@link actionFailure}. */
export interface HttpError extends Error {
  name: 'HttpError';
  status: number;
}

/** Builds the error a failed response rejects with: canonical message plus `status`. */
export function httpError(status: number): HttpError {
  const err = new Error(httpErrorMessage(status)) as HttpError;
  err.name = 'HttpError';
  err.status = status;
  return err;
}

/**
 * What a failed action writes to its error keys: `message` for `<key>` and
 * `status` for `<key>_status`. An {@link HttpError} keeps its status; a JSON
 * parse failure of a 2xx body is `Undecodable response body`; anything else
 * is a network error with status 0.
 */
export function actionFailure(err: unknown): {message: string; status: number} {
  const e = err as {name?: unknown; status?: unknown; message?: unknown} | null;
  if (e?.name === 'HttpError' && typeof e.status === 'number') {
    return {message: httpErrorMessage(e.status), status: e.status};
  }
  if (e?.name === 'SyntaxError')
    return {message: UNDECODABLE_BODY_MESSAGE, status: 0};
  return {message: networkErrorMessage(networkErrorKind(err)), status: 0};
}
