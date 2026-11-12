---
# Copyright 2026 Google LLC
#
# Licensed under the Apache License, Version 2.0 (the "License");
# you may not use this file except in compliance with the License.
# You may obtain a copy of the License at
#
#     http://www.apache.org/licenses/LICENSE-2.0
#
# Unless required by applicable law or agreed to in writing, software
# distributed under the License is distributed on an "AS IS" BASIS,
# WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
# See the License for the specific language governing permissions and
# limitations under the License.
title: "プライバシーに関するお知らせ"
sidebar_title: "プライバシー"
layout: "default"
---

AetherUX はオープンソースのマルチプラットフォーム UI
フレームワークおよび開発者ツールです。バンドルされたインタラクティブなレッスンを実行し、開発者が自身の開発サーバーで構築しているアプリケーションを端末上で開きます。ユーザー
アカウントやアナリティクス・テレメトリはなく、個人データの収集、販売、共有は行いません。

> **注:** AetherUX は Apache License 2.0 の下で公開されているオープンソース プロジェクトであり、Google
> が公式にサポートする製品ではありません。

## デバイス上にのみ保存される情報

デフォルトでは、AetherUX アプリケーションはバンドルされたインタラクティブなチュートリアルとドキュメントをデバイス上でローカルに実行します。

AetherUX を開発ホストとして使用してアプリケーションをプレビューする場合、次の情報がデバイス上にのみローカル保存されます。

*   QR コードのスキャンや手動入力で開いた最近の開発サーバー URL。
*   各オリジンを信頼済み（trusted）モードまたはサンドボックス（sandboxed）モードのどちらで開いたかの設定。
*   承認したオリジンごとのデバイス権限。
*   開いた各オリジンが保存したローカル アプリケーション状態。

開発者メニューで **Forget opened apps** を選択するか、AetherUX
をアンインストールすると、ローカルに保存されたすべてのデータが削除されます。

## 送信される情報と送信先

QR コードのスキャンやサーバー アドレスの入力によってアプリを開くと、AetherUX
は選択した開発サーバーおよびそのアプリ自身が呼び出すサーバーに接続します。

*   それらのサーバーは開いたアプリの開発者に属するものであり、AetherUX
    のものではありません。この方法で開かれたアプリは、エラーやログなどの診断情報を自身の開発サーバーに送信する場合があります。
*   開いた各アプリには独立したストレージと Cookie が割り当てられ、AetherUX や他のアプリのデータを読み取ることはできません。

## カメラ、クリップボード、位置情報

*   **カメラ**: AetherUX は開発用 QR コードのスキャンおよびユーザー操作によるカメラ プレビュー
    レッスンのためにデバイス上でカメラを使用します。QR コードのスキャンに使用されるカメラ フレームはデバイス上で処理され、外部には送信されません。
*   **オリジンごとの同意**:
    開いたアプリがカメラの使用、クリップボードの読み取り、または位置情報の取得を行う前には確認プロンプトが表示され、いつでも拒否または取り消すことができます。

## `aetherux.dev` のリンク

*   `https://aetherux.dev/open#...` のようなリンクでは、開発サーバーのアドレスは `#` の後ろに含まれており、ブラウザから
    `aetherux.dev` には送信されません。
*   `aetherux.dev` のページは外部サイトから何も読み込まず、アナリティクスも実行しません。一般的なウェブサイトと同様、ホスティング
    サービス（GitHub Pages）が IP アドレスなどの標準的なサーバー ログを記録する場合があります。

## お問い合わせ

[github.com/google/aetherux](https://github.com/google/aetherux/issues) で Issue
を作成してください。
