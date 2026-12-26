import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:go_router/go_router.dart';

import '../../core/api_client.dart';
import '../../core/session.dart';
import '../auth/auth_repository.dart';
import '../home/home_page.dart';
import '../org/org_switch.dart';
import 'confirm_dialog.dart';
import 'kb_repository.dart';
import 'models.dart';

class KbListPage extends ConsumerWidget {
  const KbListPage({super.key});

  @override
  Widget build(BuildContext context, WidgetRef ref) {
    final session = ref.watch(sessionProvider);
    final me = ref.watch(meProvider);
    return Scaffold(
      appBar: AppBar(title: const Text('知识库')),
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
            if (selected == null) {
              return const Center(child: Text('未加入组织，无法查看知识库'));
            }
            return _KbListBody(key: ValueKey(selected.id), orgId: selected.id);
          },
        ),
      ),
    );
  }
}

class _KbListBody extends ConsumerStatefulWidget {
  const _KbListBody({super.key, required this.orgId});

  final String orgId;

  @override
  ConsumerState<_KbListBody> createState() => _KbListBodyState();
}

class _KbListBodyState extends ConsumerState<_KbListBody> {
  List<KbInfo>? _kbs;
  String? _error;
  bool _loading = true;
  String? _deletingId;

  @override
  void initState() {
    super.initState();
    _fetch();
  }

  Future<void> _fetch() async {
    try {
      final list = await ref.read(kbRepositoryProvider).listKbs(widget.orgId);
      if (!mounted) return;
      setState(() {
        _kbs = list;
        _loading = false;
        _error = null;
      });
    } catch (e) {
      if (!mounted) return;
      setState(() {
        _loading = false;
        _error = kbErrorMessage(e);
      });
    }
  }

  Future<void> _load() async {
    setState(() {
      _loading = true;
      _error = null;
    });
    await _fetch();
  }

  Future<void> _openCreate() async {
    final created = await context.push<bool>('/kbs/create');
    if (created == true && mounted) {
      await _load();
    }
  }

  Future<void> _deleteKb(KbInfo kb) async {
    if (_deletingId != null) return;
    final confirmed = await showDestructiveConfirm(
      context,
      title: '删除知识库',
      content: '确定删除知识库「${kb.name}」吗？将同时删除该知识库下的全部文档、分块与向量索引，此操作不可恢复。',
      confirmKey: const Key('kb_delete_confirm'),
      cancelKey: const Key('kb_delete_cancel'),
    );
    if (!confirmed || !mounted) return;
    setState(() => _deletingId = kb.id);
    try {
      await ref
          .read(kbRepositoryProvider)
          .deleteKb(kb.id, confirmName: kb.name);
      if (!mounted) return;
      setState(() {
        _kbs = _kbs?.where((k) => k.id != kb.id).toList();
        _deletingId = null;
      });
      ScaffoldMessenger.of(context)
          .showSnackBar(const SnackBar(content: Text('知识库已删除')));
    } catch (e) {
      if (!mounted) return;
      setState(() => _deletingId = null);
      ScaffoldMessenger.of(context)
          .showSnackBar(SnackBar(content: Text(kbErrorMessage(e))));
    }
  }

  @override
  Widget build(BuildContext context) {
    final kbs = _kbs ?? const <KbInfo>[];
    return Column(
      children: [
        Padding(
          padding: const EdgeInsets.fromLTRB(16, 12, 16, 8),
          child: Row(
            children: [
              Expanded(
                child: Text(
                  '当前组织知识库',
                  style: Theme.of(context).textTheme.titleSmall,
                ),
              ),
              FilledButton.icon(
                key: const Key('kb_create_button'),
                onPressed: _loading ? null : _openCreate,
                icon: const Icon(Icons.add),
                label: const Text('新建知识库'),
              ),
            ],
          ),
        ),
        Expanded(child: _buildContent(context, kbs)),
      ],
    );
  }

  Widget _buildContent(BuildContext context, List<KbInfo> kbs) {
    if (_loading) return const Center(child: CircularProgressIndicator());
    if (_error != null) {
      return Center(
        child: Column(
          mainAxisSize: MainAxisSize.min,
          children: [
            Text(_error!),
            const SizedBox(height: 12),
            OutlinedButton(
              key: const Key('kb_list_retry'),
              onPressed: _load,
              child: const Text('重试'),
            ),
          ],
        ),
      );
    }
    if (kbs.isEmpty) {
      return const Center(child: Text('暂无知识库，点击右上角「新建知识库」开始使用'));
    }
    return RefreshIndicator(
      onRefresh: _fetch,
      child: ListView.builder(
        physics: const AlwaysScrollableScrollPhysics(),
        padding: const EdgeInsets.symmetric(horizontal: 12, vertical: 4),
        itemCount: kbs.length,
        itemBuilder: (context, index) {
          final kb = kbs[index];
          return Card(
            key: Key('kb_item_${kb.id}'),
            child: ListTile(
              title: Text(kb.name),
              subtitle: kb.description.isEmpty ? null : Text(kb.description),
              onTap: () => context.push('/kbs/${kb.id}'),
              trailing: IconButton(
                key: Key('kb_delete_${kb.id}'),
                tooltip: '删除知识库',
                icon: const Icon(Icons.delete_outline),
                onPressed: _deletingId == null ? () => _deleteKb(kb) : null,
              ),
            ),
          );
        },
      ),
    );
  }
}
