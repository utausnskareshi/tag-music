import type { ReactNode } from "react";
import {
  AlertTriangle,
  Disc3,
  FileMusic,
  HelpCircle,
  Info,
  ListChecks,
  type LucideIcon,
  Music2,
  ScrollText,
  Settings2,
  Shield,
  Wrench,
} from "lucide-react";

import {
  Card,
  CardContent,
  CardDescription,
  CardHeader,
  CardTitle,
} from "@/components/ui/card";
import {
  Table,
  TableBody,
  TableCell,
  TableHead,
  TableHeader,
  TableRow,
} from "@/components/ui/table";

/** ヘルプ画面のセクション枠（アイコン付き見出し＋本文）。 */
function Section({
  icon: Icon,
  title,
  description,
  children,
}: {
  icon: LucideIcon;
  title: string;
  description?: string;
  children: ReactNode;
}) {
  return (
    <Card>
      <CardHeader>
        <CardTitle className="flex items-center gap-2 text-base">
          <Icon className="size-5 text-primary" />
          {title}
        </CardTitle>
        {description && <CardDescription>{description}</CardDescription>}
      </CardHeader>
      <CardContent className="text-sm leading-relaxed text-muted-foreground">
        {children}
      </CardContent>
    </Card>
  );
}

/** 対応形式 × 機能の対応状況（バックエンド format.rs の capabilities に準拠）。 */
const FORMAT_ROWS: {
  format: string;
  meta: string;
  artwork: string;
  plain: string;
  synced: string;
}[] = [
  { format: "MP3", meta: "◎", artwork: "◎", plain: "◎", synced: "◎" },
  { format: "M4A / M4B / MP4", meta: "◎", artwork: "◎", plain: "◎", synced: "△" },
  { format: "FLAC", meta: "◎", artwork: "◎", plain: "◎", synced: "◎" },
  { format: "OGG / OGA / Opus", meta: "◎", artwork: "◎", plain: "◎", synced: "◎" },
  { format: "AAC", meta: "△", artwork: "△", plain: "△", synced: "△" },
  { format: "WAV", meta: "△", artwork: "△", plain: "△", synced: "△" },
  { format: "WebM", meta: "△(読取)", artwork: "△(読取)", plain: "×", synced: "×" },
];

/** ヘルプ画面: アプリの概要・使い方・対応形式・トラブル対応・制限事項・著作権。 */
export function HelpView() {
  return (
    <div className="mx-auto flex max-w-3xl flex-col gap-5 pb-10">
      {/* 1. TagMusic とは */}
      <Section
        icon={Disc3}
        title="TagMusic とは"
        description="音楽ファイルのメタデータ・アートワーク・歌詞を編集する Windows 向けアプリ"
      >
        <p>
          TagMusic は、様々な音楽ファイルにタイトルやアーティストなどの情報（メタデータ）・
          アートワーク（ジャケット画像）・歌詞を埋め込んで編集できるアプリです。
          オンラインから曲情報・アートワーク・歌詞を取得して適用することもできます
          （取得した内容を実際に書き込むかどうかは、いつでもあなたが選べます）。
        </p>
        <ul className="mt-3 list-disc space-y-1 pl-5">
          <li>
            対応形式は 11 種類（MP3 / M4A / M4B / AAC / MP4 / FLAC / OGG / OGA / Opus / WAV /
            WebM）。
          </li>
          <li>
            <span className="font-medium text-foreground">最大の特長:</span>{" "}
            時間情報のない「非同期歌詞」と、再生時間に同期する「同期歌詞（LRC）」の
            <span className="font-medium text-foreground">両方</span>
            を 1 つのファイルに埋め込めます。
          </li>
          <li>リスト画面でまとめて編集し、アートワークや歌詞は個別のパネルで編集します。</li>
        </ul>
      </Section>

      {/* 2. 基本的な使い方 */}
      <Section
        icon={ListChecks}
        title="基本的な使い方（3 ステップ）"
        description="読み込む → 編集・取得する → 書き込む"
      >
        <ol className="list-decimal space-y-2 pl-5">
          <li>
            <span className="font-medium text-foreground">読み込む</span>:
            「ファイル」画面でフォルダまたはファイルを開きます。対応形式の曲が一覧に並びます。
          </li>
          <li>
            <span className="font-medium text-foreground">編集・取得する</span>:
            セルを直接編集するか、「オンライン取得」で候補を取得して適用します。
            アートワークや歌詞は各行のパネルから編集します。
          </li>
          <li>
            <span className="font-medium text-foreground">書き込む</span>:
            「選択曲を書き込む」を押すと、変更がファイルのタグへ保存されます。
            書き込むまで元のファイルは変更されません。
          </li>
        </ol>
        <p className="mt-3 rounded-md bg-muted/50 p-3">
          <span className="font-medium text-foreground">色の意味:</span>{" "}
          <span className="text-amber-600 dark:text-amber-400">橙色</span>＝未保存の変更、{" "}
          <span className="text-emerald-600 dark:text-emerald-400">緑色</span>＝情報あり／利用可能、{" "}
          <span className="text-destructive">赤色</span>＝エラーや不足、グレー＝補足情報。
        </p>
      </Section>

      {/* 3. 画面の説明 */}
      <Section
        icon={FileMusic}
        title="画面の説明"
        description="左のメニューで画面を切り替えます"
      >
        <dl className="space-y-3">
          <div>
            <dt className="font-medium text-foreground">ファイル</dt>
            <dd>
              音楽ファイルの読み込み・一覧表示・タグ編集・書き込みを行うメイン画面。
              複数選択でまとめて編集（一括編集）でき、各行のパネルでアートワーク・歌詞を個別に編集します。
            </dd>
          </div>
          <div>
            <dt className="font-medium text-foreground">取得元</dt>
            <dd>
              オンラインで曲情報を取得するサービス（iTunes Store / Deezer / MusicBrainz）を選びます。
              切替方式で、選んだ 1 つの取得元が使われます。取得できない時は別の取得元を試してください。
            </dd>
          </div>
          <div>
            <dt className="font-medium text-foreground">設定</dt>
            <dd>
              書き込み前バックアップ（.bak の作成）の設定と、外部ツール（ffmpeg / AcoustID 用 fpcalc /
              Whisper）の導入、対応フォーマットの確認ができます。テーマ（外観）の切替は画面右上のボタンで行えます。
            </dd>
          </div>
          <div>
            <dt className="font-medium text-foreground">ヘルプ</dt>
            <dd>この画面です。使い方・トラブル対応・注意事項を確認できます。</dd>
          </div>
        </dl>
      </Section>

      {/* 4. メタデータの取得と適用 */}
      <Section
        icon={Info}
        title="メタデータの取得と適用"
        description="オンラインから候補を取得して反映する"
      >
        <ul className="list-disc space-y-1 pl-5">
          <li>
            ファイル画面で「オンライン取得」を実行すると、選択中の取得元から候補が検索されます。
          </li>
          <li>
            候補を選ぶと各項目に反映され、変更箇所が
            <span className="text-amber-600 dark:text-amber-400">橙色</span>
            （未保存）で示されます。
          </li>
          <li>
            手動でセルを編集することもできます。空欄にして書き込むと、その項目はファイルから削除されます。
          </li>
          <li>
            「選択曲を書き込む」で保存します。まとめて書き込むことも、個別に書き込むこともできます。
          </li>
        </ul>
      </Section>

      {/* 5. アートワーク */}
      <Section icon={Music2} title="アートワーク（ジャケット画像）">
        <ul className="list-disc space-y-1 pl-5">
          <li>各行のアートワーク欄から、画像の取得・差し替え・削除ができます。</li>
          <li>ローカルの画像ファイル（PNG / JPEG など）を前面カバーとして埋め込めます。</li>
          <li>オンライン取得時に取得したジャケット画像を一緒に適用することもできます。</li>
        </ul>
      </Section>

      {/* 6. 歌詞 */}
      <Section
        icon={ScrollText}
        title="歌詞（非同期・同期）"
        description="TagMusic の中核機能"
      >
        <p>歌詞には 2 種類あり、両方を 1 つのファイルに埋め込めます。</p>
        <ul className="mt-2 list-disc space-y-1 pl-5">
          <li>
            <span className="font-medium text-foreground">非同期歌詞</span>:
            時間情報のないプレーンな歌詞テキスト。
          </li>
          <li>
            <span className="font-medium text-foreground">同期歌詞（LRC）</span>:
            <span className="font-mono"> [mm:ss.xx]</span>{" "}
            の時間タグ付きで、再生位置に同期して表示できる歌詞。
          </li>
        </ul>
        <p className="mt-3">歌詞の用意の仕方は 3 通りです。</p>
        <ul className="mt-2 list-disc space-y-1 pl-5">
          <li>
            <span className="font-medium text-foreground">LRCLIB から取得</span>:
            曲名・アーティストから歌詞を検索して取得します（同期歌詞があれば取得します）。
          </li>
          <li>
            <span className="font-medium text-foreground">Whisper で生成</span>:
            音声を解析してローカルで同期歌詞を自動生成します（オプション・処理は低速）。
            本体・モデルと ffmpeg が必要です。
          </li>
          <li>
            <span className="font-medium text-foreground">手動編集</span>:
            歌詞パネルのテキスト欄を直接編集します。同期歌詞欄には時間タグ付きで入力してください。
          </li>
        </ul>
      </Section>

      {/* 7. AcoustID */}
      <Section
        icon={Disc3}
        title="音響指紋で曲を特定（AcoustID）"
        description="曲情報が無いファイルを音の特徴から特定する（オプション）"
      >
        <ul className="list-disc space-y-1 pl-5">
          <li>
            タイトル等が無いファイルでも、音の特徴（音響指紋）から曲を特定して候補を取得できます。
          </li>
          <li>
            利用には <span className="font-mono">fpcalc</span>（設定からダウンロード）と、
            無料の AcoustID API キーが必要です。
          </li>
          <li>
            API キーは acoustid.org にログイン後、
            <span className="font-mono"> acoustid.org/new-application</span>{" "}
            で「アプリケーション用 API キー」を登録して設定画面に入力します
            （ユーザー用キーは照合に使えません）。
          </li>
        </ul>
      </Section>

      {/* 8. 外部ツールのセットアップ */}
      <Section
        icon={Wrench}
        title="外部ツールのセットアップ"
        description="一部の機能は追加ツールが必要です（設定画面からダウンロード）"
      >
        <dl className="space-y-3">
          <div>
            <dt className="font-medium text-foreground">ffmpeg</dt>
            <dd>WebM の読み取りに必要です。未導入の場合は設定画面からダウンロードできます。</dd>
          </div>
          <div>
            <dt className="font-medium text-foreground">fpcalc（Chromaprint）</dt>
            <dd>AcoustID の音響指紋に必要です。設定画面からダウンロードできます。</dd>
          </div>
          <div>
            <dt className="font-medium text-foreground">Whisper 本体・モデル</dt>
            <dd>
              同期歌詞の自動生成に必要です。モデルは tiny / base / small から選べます
              （大きいほど高精度で低速）。生成には ffmpeg も必要です。
            </dd>
          </div>
        </dl>
        <p className="mt-3 text-xs">
          ダウンロードした各ツール・モデルはアプリ内に保存され、アンインストール時に削除されます。
        </p>
      </Section>

      {/* 9. 対応形式と機能 */}
      <Section
        icon={Settings2}
        title="対応形式と機能"
        description="◎ 対応 ／ △ 限定対応（標準外・プレイヤー依存） ／ × 非対応"
      >
        <div className="overflow-x-auto">
          <Table>
            <TableHeader>
              <TableRow>
                <TableHead>形式</TableHead>
                <TableHead className="text-center">メタデータ</TableHead>
                <TableHead className="text-center">アート</TableHead>
                <TableHead className="text-center">非同期歌詞</TableHead>
                <TableHead className="text-center">同期歌詞</TableHead>
              </TableRow>
            </TableHeader>
            <TableBody>
              {FORMAT_ROWS.map((r) => (
                <TableRow key={r.format}>
                  <TableCell className="font-medium text-foreground">
                    {r.format}
                  </TableCell>
                  <TableCell className="text-center">{r.meta}</TableCell>
                  <TableCell className="text-center">{r.artwork}</TableCell>
                  <TableCell className="text-center">{r.plain}</TableCell>
                  <TableCell className="text-center">{r.synced}</TableCell>
                </TableRow>
              ))}
            </TableBody>
          </Table>
        </div>
        <p className="mt-3 text-xs">
          △（限定対応）は規格上の標準外で、再生ソフトによっては読めない場合があります。
          WebM は読み取り専用で、タグの書き込みには対応していません。
        </p>
      </Section>

      {/* 10. トラブルシューティング */}
      <Section
        icon={HelpCircle}
        title="困ったときは"
        description="よくある症状と対処法"
      >
        <dl className="space-y-3">
          <div>
            <dt className="font-medium text-foreground">オンライン取得で情報が見つからない</dt>
            <dd>
              曲名・アーティストの綴りを確認し、別の「取得元」に切り替えて再試行してください。
              ネット接続も確認してください。
            </dd>
          </div>
          <div>
            <dt className="font-medium text-foreground">「混雑しています／少し待って」と出る</dt>
            <dd>
              取得元のレート制限です。少し時間をおいてから再試行してください。
            </dd>
          </div>
          <div>
            <dt className="font-medium text-foreground">書き込みに失敗する</dt>
            <dd>
              対象ファイルが他のアプリ（プレーヤー等）で開かれていないか、
              ファイルが読み取り専用になっていないかを確認してください。
            </dd>
          </div>
          <div>
            <dt className="font-medium text-foreground">WebM が編集できない</dt>
            <dd>
              WebM は仕様上タグの書き込みに対応していません（読み取りのみ）。
              読み取りにも ffmpeg が必要です。
            </dd>
          </div>
          <div>
            <dt className="font-medium text-foreground">歌詞の自動生成（Whisper）が使えない／遅い</dt>
            <dd>
              設定画面で「本体」「モデル」「ffmpeg」がすべて導入済みか確認してください。
              生成は曲の長さとパソコンの性能により数分かかることがあります。
            </dd>
          </div>
          <div>
            <dt className="font-medium text-foreground">AcoustID が「キーが不正」になる</dt>
            <dd>
              acoustid.org/new-application の「アプリケーション用 API キー」を使ってください。
              前後の空白は自動で除去されます。
            </dd>
          </div>
        </dl>
      </Section>

      {/* 11. 制限事項 */}
      <Section icon={AlertTriangle} title="制限事項">
        <ul className="list-disc space-y-1 pl-5">
          <li>WebM はタグの書き込みに非対応です（ffmpeg 経由の読み取りのみ）。</li>
          <li>
            AAC・WAV への ID3 タグは規格上の標準外で、再生ソフトによっては認識されないことがあります。
          </li>
          <li>同期歌詞の自動生成（Whisper）は処理が低速で、CPU 負荷が高くなります。</li>
          <li>
            オンライン取得・歌詞取得・各ツールのダウンロードにはインターネット接続が必要です。
          </li>
          <li>Windows 向けアプリです。</li>
        </ul>
      </Section>

      {/* 12. 著作権・免責 */}
      <Section icon={Shield} title="著作権・注意事項">
        <ul className="list-disc space-y-2 pl-5">
          <li>
            オンラインで取得した歌詞・アートワーク・曲情報には、それぞれ著作権・権利があります。
            私的利用の範囲を超える複製・再配布は行わないでください。
          </li>
          <li>
            タグの書き込みはファイルを直接変更します。大切なファイルは、設定の
            「書き込み前にバックアップ」を有効にするか、事前にコピーを取っておくことをおすすめします。
          </li>
          <li>
            本アプリの利用によって生じたいかなる損害についても、利用者の自己責任となります。
          </li>
        </ul>
      </Section>
    </div>
  );
}
