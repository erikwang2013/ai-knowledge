import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

// 这里只测下载自己的判断，axios/antd 那一层整体替掉
const { blob, toast } = vi.hoisted(() => ({ blob: vi.fn(), toast: vi.fn() }));
vi.mock('./client', () => ({ http: { blob } }));
vi.mock('antd', () => ({ message: { error: toast } }));

import { downloadCsv } from './download';
import { attachApi } from './attach';

// Node 里没有 document / createObjectURL，用最小的桩替换掉，断言“点了哪个链接、下载了什么”
const anchor = { href: '', download: '', click: vi.fn() };
const createObjectURL = vi.fn(() => 'blob:stub');
const revokeObjectURL = vi.fn();

beforeEach(() => {
  blob.mockReset();
  toast.mockReset();
  anchor.href = '';
  anchor.download = '';
  anchor.click.mockClear();
  createObjectURL.mockClear();
  revokeObjectURL.mockClear();
  vi.stubGlobal('document', { createElement: () => anchor });
  vi.stubGlobal('URL', { createObjectURL, revokeObjectURL });
});

afterEach(() => vi.unstubAllGlobals());

describe('downloadCsv', () => {
  it('HTTP 200 但体是 JSON 信封时不落盘，提示后端消息且不抛未处理异常', async () => {
    blob.mockResolvedValue({
      data: new Blob([JSON.stringify({ code: 40301, msg: '没有导出权限', data: null })], {
        type: 'application/json',
      }),
    });

    await expect(downloadCsv('/export/admins', undefined, 'admins')).resolves.toBeUndefined();
    expect(toast).toHaveBeenCalledWith('没有导出权限');
    expect(createObjectURL).not.toHaveBeenCalled();
    expect(anchor.click).not.toHaveBeenCalled();
  });

  it('JSON 信封没有 msg 时用默认文案', async () => {
    blob.mockResolvedValue({ data: new Blob(['{"code":500}'], { type: 'application/json' }) });

    await downloadCsv('/export/admins', undefined, 'admins');
    expect(toast).toHaveBeenCalledWith('导出失败');
    expect(anchor.click).not.toHaveBeenCalled();
  });

  it('请求失败也统一提示，不产生未处理 rejection', async () => {
    blob.mockRejectedValue(new Error('网络炸了'));

    await expect(downloadCsv('/export/admins', undefined, 'admins')).resolves.toBeUndefined();
    expect(toast).toHaveBeenCalledWith('网络炸了');
    expect(anchor.click).not.toHaveBeenCalled();
  });

  it('正常 CSV：带上过滤参数取 blob，用 object URL 触发下载，用完即 revoke', async () => {
    const csv = new Blob(['id,name\n1,张三\n'], { type: 'text/csv' });
    blob.mockResolvedValue({ data: csv });

    await downloadCsv('/export/admins', { keyword: 'zhang' }, 'admins');

    expect(blob).toHaveBeenCalledWith('/export/admins', { keyword: 'zhang' });
    expect(createObjectURL).toHaveBeenCalledWith(csv);
    expect(anchor.href).toBe('blob:stub');
    expect(anchor.download).toMatch(/^admins-\d{8}\.csv$/);
    expect(anchor.click).toHaveBeenCalledTimes(1);
    expect(revokeObjectURL).toHaveBeenCalledWith('blob:stub');
    expect(toast).not.toHaveBeenCalled();
  });
});

describe('attachApi.download', () => {
  const row = { id: 'att1', name: '设计稿.png' } as unknown as Parameters<typeof attachApi.download>[0];

  it('200 JSON 信封不当作文件保存，提示错误文案', async () => {
    blob.mockResolvedValue({
      data: new Blob([JSON.stringify({ code: 40301, msg: '没有权限下载' })], { type: 'application/json' }),
    });

    await attachApi.download(row);
    expect(toast).toHaveBeenCalledWith('没有权限下载');
    expect(createObjectURL).not.toHaveBeenCalled();
    expect(anchor.click).not.toHaveBeenCalled();
  });

  it('正常文件按原始文件名落盘', async () => {
    const file = new Blob(['png-bytes'], { type: 'image/png' });
    blob.mockResolvedValue({ data: file });

    await attachApi.download(row);
    expect(blob).toHaveBeenCalledWith('/attachments/att1');
    expect(createObjectURL).toHaveBeenCalledWith(file);
    expect(anchor.download).toBe('设计稿.png');
    expect(anchor.click).toHaveBeenCalledTimes(1);
    expect(toast).not.toHaveBeenCalled();
  });
});
