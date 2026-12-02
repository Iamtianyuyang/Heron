import { enableAutoUnmount, flushPromises, mount } from '@vue/test-utils';
import { reactive } from 'vue';
import { afterEach, describe, expect, it, vi } from 'vitest';
import AgentSettingsDialog from '../AgentSettingsDialog.vue';
import { AgentSessionKey } from '../../composables/useAgentSession';
import { BridgeKey } from '../../lib/bridge';

enableAutoUnmount(afterEach);

const observation = { id: 1, title: '旧结果', type: 'decision', createdAt: 'today', content: 'content' };
const status = { binary: 'engram', version: '3', daemon: true, port: 7437, piPackage: 'package', project: 'project', error: null };
function deferred<T>() {
  let resolve!: (value: T) => void;
  let reject!: (cause: Error) => void;
  const promise = new Promise<T>((yes, no) => { resolve = yes; reject = no; });
  return { promise, resolve, reject };
}
function setup(recent: () => Promise<any[]>, search: (query: string) => Promise<any[]>) {
  const state = reactive({ settingsOpen: true, settingsSection: 'advanced', settings: null, runtimeCapabilities: [], agentCatalog: null, agentModels: [], agentModelsLoading: false, agentCatalogError: '', agentModelsError: '', agentModelsFetched: false, localAgents: [], error: '', settingsSaving: false });
  return mount(AgentSettingsDialog, { global: { stubs: { teleport: true }, provide: {
    [AgentSessionKey as symbol]: { state, loadRuntimeSettings: async () => null, refreshCatalog: async () => {}, closeSettings: vi.fn() },
    [BridgeKey as symbol]: { memoryStatus: async () => status, memoryRecent: recent, memorySearch: search },
  } } });
}

describe('project memory browsing', () => {
  it('distinguishes empty recent records, an unmatched query, and a failed search', async () => {
    const search = vi.fn().mockResolvedValueOnce([]).mockRejectedValueOnce(new Error('offline'));
    const wrapper = setup(async () => [], search);
    await flushPromises();
    expect(wrapper.text()).toContain('还没有项目记忆');
    const input = wrapper.get('input[placeholder="搜索项目记忆"]');
    await input.setValue('needle');
    await input.trigger('keyup.enter');
    await flushPromises();
    expect(wrapper.text()).toContain('needle');
    expect(wrapper.text()).not.toContain('还没有项目记忆');
    await input.trigger('keyup.enter');
    await flushPromises();
    expect(wrapper.text()).toContain('offline');
    expect(wrapper.text()).not.toContain('还没有项目记忆');
    expect(wrapper.text()).not.toContain('没有匹配');
    wrapper.unmount();
  });

  it('does not allow an older recent request to replace a newer search', async () => {
    const pending = deferred<any[]>();
    const wrapper = setup(() => pending.promise, async () => []);
    await flushPromises();
    const input = wrapper.get('input[placeholder="搜索项目记忆"]');
    await input.setValue('needle');
    await input.trigger('keyup.enter');
    await flushPromises();
    pending.resolve([observation]);
    await flushPromises();
    expect(wrapper.text()).not.toContain('旧结果');
    expect(wrapper.text()).toContain('needle');
    wrapper.unmount();
  });
});
