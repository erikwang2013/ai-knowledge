import 'dart:async';

import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:go_router/go_router.dart';

import 'confirm_dialog.dart';
import 'doc_submit_sheet.dart';
import 'kb_repository.dart';
import 'models.dart';

String _sourceLabel(String sourceType) => switch (sourceType) {
      'file' => '文件',
      'url' => '网页',
      'qa' => '问答',
      'note' => '笔记',
      _ => sourceType.isEmpty ? '文档' : sourceType,
    };

class KbDetailPage extends ConsumerStatefulWidget {
  const KbDetailPage({super.key, required this.kbId});

  final String kbId;

  @override
  ConsumerState<KbDetailPage> createState() => _KbDetailPageState();
}

class _KbDetailPageState extends ConsumerState<KbDetailPage> {
  KbInfo? _kb;
  String? _kbError;
  bool _loadingKb = true;

  List<KbDocument> _docs = const [];
  int _docTotal = 0;
  String? _docError;
  bool _loadingDocs = true;
  bool _docsFetching = false;
  int _docsRequestId = 0;
  String? _busyDocId;
  Timer? _pollTimer;

  @override
  void initState() {
    super.initState();
    _fetchKb();
    _fetchDocs(silent: false);
    _pollTimer = Timer.periodic(const Duration(seconds: 3), (_) => _pollDocs());
  }

  @override
  void dispose() {
    _pollTimer?.cancel();
    super.dispose();
  }

  Future<void> _fetchKb() async {
    try {
      final kb = await ref.read(kbRepositoryProvider).getKb(widget.kbId);
      if (!mounted) return;
      setState(() {
        _kb = kb;
        _loadingKb = false;
        _kbError = null;
      });
    } catch (e) {
      if (!mounted) return;
      setState(() {
        _loadingKb = false;
        _kbError = kbErrorMessage(e);
      });
    }
  }

  Future<void> _loadDocs({bool silent = false}) async {
    if (!silent) {
      setState(() {
        _loadingDocs = true;
        _docError = null;
      });
    }
    await _fetchDocs(silent: silent);
  }

  Future<void> _fetchDocs({required bool silent}) async {
    if (silent && _docsFetching) return;
    final requestId = ++_docsRequestId;
    _docsFetching = true;
    try {
      final page = await ref
          .read(kbRepositoryProvider)
          .listDocuments(widget.kbId, page: 1, size: 50);
      if (!mounted || requestId != _docsRequestId) return;
      setState(() {
        _docs = page.list;
        _docTotal = page.total;
        _loadingDocs = false;
        _docError = null;
      });
    } catch (e) {
      if (!mounted || requestId != _docsRequestId) return;
      if (!silent) {
        setState(() {
          _loadingDocs = false;
          _docError = kbErrorMessage(e);
        });
      }
    } finally {
      if (requestId == _docsRequestId) _docsFetching = false;
    }
  }

  Future<void> _pollDocs() async {
    if (!mounted || _docsFetching || _busyDocId != null) return;
    if (!(ModalRoute.of(context)?.isCurrent ?? true)) return;
    await _loadDocs(silent: true);
  }

  Future<void> _openSubmit() async {
    final submitted = await showModalBottomSheet<bool>(
      context: context,
      isScrollControlled: true,
      enableDrag: false,
      builder: (_) => DocSubmitSheet(kbId: widget.kbId),
    );
    if (submitted == true && mounted) {
      await _loadDocs(silent: true);
    }
  }

  Future<void> _retryDoc(KbDocument doc) async {
    if (_busyDocId != null) return;
    setState(() => _busyDocId = doc.id);
    try {
      await ref.read(kbRepositoryProvider).retryDocument(doc.id);
      if (!mounted) return;
      setState(() => _busyDocId = null);
      await _loadDocs(silent: true);
    } catch (e) {
      if (!mounted) return;
      setState(() => _busyDocId = null);
      ScaffoldMessenger.of(context)
          .showSnackBar(SnackBar(content: Text(kbErrorMessage(e))));
    }
  }

  Future<void> _reindexDoc(KbDocument doc) async {
    if (_busyDocId != null) return;
    final confirmed = await showDestructiveConfirm(
      context,
      title: '重建文档索引',
      content:
          '确定重建文档「${doc.title}」的索引吗？将重新分块并生成向量（当前 ${doc.chunkCount} 个分块）。',
      confirmLabel: '重建',
      confirmKey: const Key('doc_reindex_confirm'),
      cancelKey: const Key('doc_reindex_cancel'),
    );
    if (!confirmed || !mounted) return;
    setState(() => _busyDocId = doc.id);
    try {
      await ref.read(kbRepositoryProvider).reindexDocument(doc.id);
      if (!mounted) return;
      setState(() => _busyDocId = null);
      await _loadDocs(silent: true);
    } catch (e) {
      if (!mounted) return;
      setState(() => _busyDocId = null);
      ScaffoldMessenger.of(context)
          .showSnackBar(SnackBar(content: Text(kbErrorMessage(e))));
    }
  }

  Future<void> _deleteDoc(KbDocument doc) async {
    if (_busyDocId != null) return;
    final confirmed = await showDestructiveConfirm(
      context,
      title: '删除文档',
      content:
          '确定删除文档「${doc.title}」吗？将同时删除其 ${doc.chunkCount} 个分块与向量索引，此操作不可恢复。',
      confirmKey: const Key('doc_delete_confirm'),
      cancelKey: const Key('doc_delete_cancel'),
    );
    if (!confirmed || !mounted) return;
    setState(() => _busyDocId = doc.id);
    try {
      await ref.read(kbRepositoryProvider).deleteDocument(doc.id);
      if (!mounted) return;
      setState(() => _busyDocId = null);
      await _loadDocs(silent: true);
    } catch (e) {
      if (!mounted) return;
      setState(() => _busyDocId = null);
      ScaffoldMessenger.of(context)
          .showSnackBar(SnackBar(content: Text(kbErrorMessage(e))));
    }
  }

  @override
  Widget build(BuildContext context) {
    final kb = _kb;
    return Scaffold(
      appBar: AppBar(
        title: Text(kb?.name ?? '知识库详情'),
        actions: [
          TextButton(
            key: const Key('kb_retrieval_test_button'),
            onPressed: () =>
                context.push('/kbs/${widget.kbId}/retrieval-test'),
            child: const Text('检索测试'),
          ),
        ],
      ),
      floatingActionButton: FloatingActionButton.extended(
        key: const Key('kb_detail_submit'),
        onPressed: _openSubmit,
        icon: const Icon(Icons.add),
        label: const Text('提交知识'),
      ),
      body: _buildBody(context, kb),
    );
  }

  Widget _buildBody(BuildContext context, KbInfo? kb) {
    if (_loadingKb) return const Center(child: CircularProgressIndicator());
    if (_kbError != null) {
      return Center(
        child: Column(
          mainAxisSize: MainAxisSize.min,
          children: [
            Text(_kbError!),
            const SizedBox(height: 12),
            OutlinedButton(
              key: const Key('kb_detail_retry'),
              onPressed: () {
                setState(() {
                  _loadingKb = true;
                  _kbError = null;
                });
                _fetchKb();
              },
              child: const Text('重试'),
            ),
          ],
        ),
      );
    }
    return RefreshIndicator(
      onRefresh: () => _loadDocs(silent: true),
      child: ListView(
        physics: const AlwaysScrollableScrollPhysics(),
        padding: const EdgeInsets.fromLTRB(16, 12, 16, 96),
        children: [
          if (kb != null && kb.description.isNotEmpty)
            Padding(
              padding: const EdgeInsets.only(bottom: 4),
              child: Text(
                kb.description,
                style: Theme.of(context).textTheme.bodyMedium,
              ),
            ),
          Text('文档（$_docTotal）', style: Theme.of(context).textTheme.titleSmall),
          const SizedBox(height: 4),
          if (_loadingDocs)
            const Padding(
              padding: EdgeInsets.symmetric(vertical: 32),
              child: Center(child: CircularProgressIndicator()),
            )
          else if (_docError != null)
            Column(
              children: [
                const SizedBox(height: 24),
                Text(_docError!),
                const SizedBox(height: 12),
                OutlinedButton(
                  key: const Key('kb_detail_docs_retry'),
                  onPressed: () => _loadDocs(),
                  child: const Text('重试'),
                ),
              ],
            )
          else if (_docs.isEmpty)
            const Padding(
              padding: EdgeInsets.symmetric(vertical: 32),
              child: Center(child: Text('暂无文档，点击右下角「提交知识」添加')),
            )
          else
            for (final doc in _docs) _buildDocItem(context, doc),
        ],
      ),
    );
  }

  Widget _buildDocItem(BuildContext context, KbDocument doc) {
    final scheme = Theme.of(context).colorScheme;
    final statusColor = switch (doc.status) {
      3 => Colors.green.shade700,
      4 => scheme.error,
      _ => scheme.primary,
    };
    return Card(
      key: Key('doc_item_${doc.id}'),
      margin: const EdgeInsets.symmetric(vertical: 4),
      child: InkWell(
        borderRadius: BorderRadius.circular(12),
        onTap: () => context.push('/kbs/${widget.kbId}/docs/${doc.id}'),
        child: Padding(
          padding: const EdgeInsets.fromLTRB(12, 8, 4, 8),
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.start,
            children: [
              Row(
                children: [
                  Expanded(
                    child: Text(
                      doc.title.isEmpty ? '未命名文档' : doc.title,
                      maxLines: 1,
                      overflow: TextOverflow.ellipsis,
                      style: Theme.of(context).textTheme.titleSmall,
                    ),
                  ),
                  const SizedBox(width: 8),
                  Text(
                    doc.statusLabel,
                    key: Key('doc_status_${doc.id}'),
                    style: TextStyle(
                      color: statusColor,
                      fontWeight: FontWeight.w600,
                    ),
                  ),
                  IconButton(
                    key: Key('doc_delete_${doc.id}'),
                    tooltip: '删除文档',
                    icon: const Icon(Icons.delete_outline, size: 20),
                    onPressed:
                        _busyDocId == null ? () => _deleteDoc(doc) : null,
                  ),
                ],
              ),
              if (doc.error.isNotEmpty)
                Padding(
                  padding: const EdgeInsets.only(top: 2, bottom: 4),
                  child: Text(
                    doc.error,
                    key: Key('doc_error_${doc.id}'),
                    style: TextStyle(color: scheme.error, fontSize: 12),
                  ),
                ),
              Row(
                children: [
                  Expanded(
                    child: Text(
                      '${_sourceLabel(doc.sourceType)} · ${doc.chunkCount} 个分块',
                      style: Theme.of(context).textTheme.bodySmall,
                    ),
                  ),
                  if (doc.isFailed)
                    TextButton(
                      key: Key('doc_retry_${doc.id}'),
                      onPressed:
                          _busyDocId == null ? () => _retryDoc(doc) : null,
                      child: const Text('重试'),
                    ),
                  TextButton(
                    key: Key('doc_reindex_${doc.id}'),
                    onPressed:
                        _busyDocId == null ? () => _reindexDoc(doc) : null,
                    child: const Text('重建索引'),
                  ),
                ],
              ),
            ],
          ),
        ),
      ),
    );
  }
}
