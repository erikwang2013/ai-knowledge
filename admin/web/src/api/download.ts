import dayjs from 'dayjs';
import { message } from 'antd';
import { t } from '../i18n';
import { http } from './client';

/** 200 也可能是 JSON 错误信封（blob 下载场景），解析出错误文案；正常二进制返回 null。 */
export async function blobEnvelopeError(blob: Blob, fallback: string): Promise<string | null> {
  if (!blob.type.includes('json')) return null;
  try {
    const body = JSON.parse(await blob.text()) as { msg?: string };
    return body.msg || fallback;
  } catch {
    return fallback;
  }
}

/** 用临时 <a download> 把 blob 落盘。 */
export function saveBlob(blob: Blob, filename: string) {
  const href = URL.createObjectURL(blob);
  const a = document.createElement('a');
  a.href = href;
  a.download = filename;
  a.click();
  URL.revokeObjectURL(href);
}

/**
 * 带 Bearer 的附件下载：window.open 不会带 Authorization 头，所以走 axios 取 blob，
 * 再用临时 <a download> 落盘。文件名形如 admins-20261006.csv。
 * 内部统一兜底并 message.error，调用方可以安全地 `void downloadCsv(...)`。
 */
export async function downloadCsv(url: string, params: object | undefined, name: string) {
  try {
    const res = await http.blob(url, params);
    const error = await blobEnvelopeError(res.data, t('common.export_failed'));
    if (error) throw new Error(error);
    saveBlob(res.data, `${name}-${dayjs().format('YYYYMMDD')}.csv`);
  } catch (e) {
    message.error(e instanceof Error && e.message ? e.message : t('common.export_failed'));
  }
}
