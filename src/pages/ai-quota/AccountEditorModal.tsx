import { useRef, useState, type FormEvent } from 'react';
import { X } from 'lucide-react';
import type { RadarAccount as Account, RadarView } from '../../api/types';
import { Button } from '../../components/ui';
import { useAppStore } from '../../store/useAppStore';
import { control, line, panel, platforms } from './display';
import type { RadarModel } from './useRadar';

const links: Record<string, string> = {
  openai: 'https://chatgpt.com/',
  anthropic: 'https://claude.ai/',
  gemini: 'https://gemini.google.com/',
  deepseek: 'https://chat.deepseek.com/',
};

interface EditorProps extends Pick<RadarModel, 'list' | 'busy' | 'run'> {
  v: RadarView;
  editing: string;
  edit: (action: string) => void;
  selected?: Account;
}

// Keep the forms in the page and preserve their reset behavior when switching actions.
export function AccountEditorModal({ v, list, busy, run, editing, edit, selected }: EditorProps) {
  const profiles = useAppStore((s) => s.bootstrap?.profiles);
  const [mode, choose] = useState('api_key');
  const [provider, platform] = useState('openai');
  const web = mode === 'browser_profile';
  const form = useRef<HTMLFormElement>(null);

  async function submit(e: FormEvent<HTMLFormElement>) {
    e.preventDefault();
    if (busy) return;
    const submitted = e.currentTarget;
    const data: Record<string, unknown> = Object.fromEntries(new FormData(e.currentTarget));
    for (const k of ['priority', 'port', 'profileId', 'lowThresholdPercent', 'windowSec', 'cooldownSec'])
      if (data[k]) data[k] = Number(data[k]);
    if (data.resetAtMs) data.resetAtMs = new Date(String(data.resetAtMs)).getTime();
    else delete data.resetAtMs;
    if (editing === 'gateway') {
      data.enabled = true;
      data.independent = data.independent === 'on';
    }
    if (editing === 'add') {
      data.provider = provider;
      data.mode = mode;
    }
    if (await run(editing, data) && form.current === submitted) {
      edit('');
      form.current?.reset();
    }
  }

  return (
    <>
      {editing === 'set_filter' && (
        <form ref={form} className={panel + ' space-y-3'} onSubmit={submit}>
          <input type="hidden" name="accountId" value={selected?.id} />
          <label>
            模型前缀 · {selected?.name}
            <input
              name="modelFilter"
              defaultValue={selected?.modelFilter}
              className={control}
              maxLength={256}
              placeholder="gpt-,o3-（留空匹配同协议全部模型）"
            />
          </label>
          <div className={line}>
            <Button type="submit" variant="primary" size="sm">
              保存
            </Button>
            <Button size="sm" onClick={() => edit('')}>
              取消
            </Button>
          </div>
        </form>
      )}
      {editing && editing !== 'set_filter' && (
        <form
          key={editing}
          ref={form}
          onSubmit={submit}
          className={panel + ' space-y-3'}
          data-testid="ai-form"
        >
          <div className={line}>
            <h2 className="text-ink font-semibold text-sm">
              {editing === 'add'
                ? '添加本机账号'
                : editing === 'gateway'
                  ? '启用本机网关'
                  : editing === 'delete'
                    ? '移除账号'
                    : '设置冷却时间'}
            </h2>
            <Button
              className="ml-auto"
              variant="ghost"
              size="icon-xs"
              aria-label="取消操作"
              onClick={() => edit('')}
            >
              <X size={14} />
            </Button>
          </div>
          {editing === 'add' ? (
            <>
              <div className="grid grid-cols-4 gap-3">
                <label>
                  类型
                  <select
                    className={control}
                    value={mode}
                    onChange={(e) => {
                      choose(e.target.value);
                      platform('openai');
                    }}
                  >
                    <option value="api_key">API 密钥</option>
                    <option value="browser_profile">隔离窗口</option>
                  </select>
                </label>
                <label>
                  服务商
                  <select
                    className={control}
                    value={provider}
                    onChange={(e) => platform(e.target.value)}
                  >
                    {Object.entries(platforms)
                      .filter(([k]) => !web || links[k])
                      .map(([k, n]) => (
                        <option key={k} value={k}>
                          {n}
                        </option>
                      ))}
                  </select>
                </label>
                <label>
                  显示名称
                  <input
                    className={control}
                    name="name"
                    maxLength={32}
                    required
                    placeholder="请勿填写凭据"
                  />
                </label>
                <label>
                  分组
                  <input
                    className={control}
                    name="group"
                    defaultValue="默认组"
                    maxLength={24}
                    required
                  />
                </label>
                {web ? (
                  <>
                    <label>
                      绑定窗口
                      <select className={control} name="profileId" required>
                        {profiles
                          ?.filter((p) => !p.archived && !p.trashed)
                          .map((p) => (
                            <option key={p.id} value={p.id}>
                              {p.config.name}
                            </option>
                          ))}
                      </select>
                    </label>
                    <label>
                      重置周期
                      <select className={control} name="windowSec">
                        <option value="18000">5 小时</option>
                        <option value="86400">每天</option>
                        <option value="604800">每周</option>
                      </select>
                    </label>
                    <label>
                      打开地址
                      <input
                        key={provider}
                        className={control}
                        name="url"
                        type="url"
                        required
                        defaultValue={links[provider]}
                      />
                    </label>
                  </>
                ) : (
                  <>
                    <label>
                      API 密钥
                      <input
                        className={control}
                        name="apiKey"
                        type="password"
                        autoComplete="new-password"
                        required
                        minLength={8}
                        placeholder="由 Windows DPAPI 保存"
                      />
                    </label>
                    {['new_api', 'openai_compatible'].includes(provider) && (
                      <label>
                        上游地址
                        <input
                          className={control}
                          name="baseUrl"
                          type="url"
                          required
                          placeholder="https://example.com/v1"
                        />
                      </label>
                    )}
                    <label>
                      模型前缀
                      <input
                        name="modelFilter"
                        className={control}
                        placeholder="gpt-,o3-（留空不限）"
                        maxLength={256}
                      />
                    </label>
                    <label>
                      低额阈值 (%)
                      <input
                        className={control}
                        name="lowThresholdPercent"
                        type="number"
                        min={0}
                        max={100}
                        defaultValue={15}
                      />
                    </label>
                  </>
                )}
                <label>
                  优先级 · 数字越小越优先
                  <input
                    className={control}
                    name="priority"
                    type="number"
                    min={1}
                    max={999}
                    defaultValue={list.length + 1}
                  />
                </label>
              </div>
              <p>
                {web
                  ? '使用本机已创建的环境。计时器只记录手动标记，不读取第三方登录信息。'
                  : '同组优先。组内无可用账号时，网关会尝试其他组中协议和模型匹配的已启用账号。仅添加有权独立使用的凭据。'}
              </p>
            </>
          ) : editing === 'gateway' ? (
            <>
              <div className="grid grid-cols-[1fr_2fr] gap-3">
                <label>
                  回环端口
                  <input
                    className={control}
                    type="number"
                    min={1024}
                    max={65535}
                    required
                    name="port"
                    defaultValue={v.gatewayPort}
                  />
                </label>
                <label>
                  本机 Bearer 令牌
                  <input
                    className={control}
                    type="password"
                    required
                    minLength={20}
                    autoComplete="new-password"
                    name="token"
                    placeholder="请输入 20 位以上独立随机令牌，供本机客户端使用"
                  />
                </label>
              </div>
              <label className={line}>
                <input type="checkbox" required name="independent" />
                我确认启用的上游均独立授权，允许按协议和模型匹配转发请求，包括同组无可用账号时跨组切换，并遵守服务商的共同限额。
              </label>
            </>
          ) : (
            <>
              <input type="hidden" name="accountId" value={selected?.id} />
              <p>
                {selected?.name} ·{' '}
                {editing === 'delete'
                  ? '只从本机雷达移除，保留原隔离窗口和上游账号。'
                  : '优先使用指定重置时刻，留空则按时长计时。'}
              </p>
              {editing === 'mark_cooldown' && (
                <div className="grid gap-3 grid-cols-2">
                  <label>
                    时长（秒）
                    <input
                      className={control}
                      type="number"
                      name="cooldownSec"
                      min={1}
                      max={2592000}
                      defaultValue={selected?.windowSec}
                    />
                  </label>
                  <label>
                    重置时刻
                    <input type="datetime-local" className={control} name="resetAtMs" />
                  </label>
                </div>
              )}
            </>
          )}
          <Button
            data-testid="ai-submit"
            loading={busy}
            type="submit"
            variant={editing === 'delete' ? 'danger' : 'primary'}
          >
            {editing === 'delete' ? '确认移除' : editing === 'gateway' ? '确认启用' : '保存'}
          </Button>
        </form>
      )}
    </>
  );
}
