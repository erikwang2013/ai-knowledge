import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:go_router/go_router.dart';

import '../../core/api_client.dart';
import '../../core/session.dart';
import '../auth/auth_repository.dart';
import '../org/org_switch.dart';

final meProvider = FutureProvider.autoDispose<MeData>(
  (ref) => ref.watch(authRepositoryProvider).fetchMe(),
);

class HomePage extends ConsumerStatefulWidget {
  const HomePage({super.key});

  @override
  ConsumerState<HomePage> createState() => _HomePageState();
}

class _HomePageState extends ConsumerState<HomePage> {
  bool _loggingOut = false;

  Future<void> _logout() async {
    if (_loggingOut) return;
    final session = ref.read(sessionProvider);
    final repository = ref.read(authRepositoryProvider);
    setState(() => _loggingOut = true);
    try {
      await repository.logout();
    } catch (_) {
      // 登出接口失败也要清本地会话
    }
    // 401 时 ApiClient 已清会话并跳转登录；其它失败路径这里兜底清本地会话
    if (session.isAuthenticated) {
      await session.clear();
    }
    if (mounted) setState(() => _loggingOut = false);
  }

  @override
  Widget build(BuildContext context) {
    final session = ref.watch(sessionProvider);
    final me = ref.watch(meProvider);
    return Scaffold(
      appBar: AppBar(
        title: const Text('AI 知识库'),
        actions: [
          TextButton(
            key: const Key('home_logout'),
            onPressed: _loggingOut ? null : _logout,
            child: const Text('退出登录'),
          ),
        ],
      ),
      body: me.when(
        loading: () => const Center(child: CircularProgressIndicator()),
        error: (error, _) => Center(
          child: Column(
            mainAxisSize: MainAxisSize.min,
            children: [
              Text(error is ApiException ? authErrorMessage(error) : '加载失败，请稍后重试'),
              const SizedBox(height: 12),
              OutlinedButton(
                onPressed: () => ref.invalidate(meProvider),
                child: const Text('重试'),
              ),
            ],
          ),
        ),
        data: (data) => ListenableBuilder(
          listenable: session,
          builder: (context, _) {
            final selected = pickSelectedOrg(data, session.currentOrgId);
            return SingleChildScrollView(
              padding: const EdgeInsets.all(16),
              child: Column(
                crossAxisAlignment: CrossAxisAlignment.stretch,
                children: [
                  Text(
                    '当前组织：${selected?.name ?? '未加入组织'}',
                    key: const Key('home_current_org'),
                    style: Theme.of(context).textTheme.titleMedium,
                  ),
                  const SizedBox(height: 8),
                  Text('${data.user.nickname} (@${data.user.username})'),
                  const SizedBox(height: 16),
                  Text('切换组织', style: Theme.of(context).textTheme.titleSmall),
                  OrgSwitch(
                    orgs: data.orgs,
                    selectedId: selected?.id,
                    onSelected: session.switchOrg,
                  ),
                  const SizedBox(height: 32),
                  Center(
                    child: FilledButton.icon(
                      key: const Key('home_kb_entry'),
                      onPressed:
                          selected == null ? null : () => context.push('/kbs'),
                      icon: const Icon(Icons.menu_book_outlined),
                      label: const Text('进入知识库'),
                    ),
                  ),
                ],
              ),
            );
          },
        ),
      ),
    );
  }
}
