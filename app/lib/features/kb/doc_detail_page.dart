import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:go_router/go_router.dart';

import 'chunk_sheets.dart';
import 'chunk_tile.dart';
import 'confirm_dialog.dart';
import 'kb_repository.dart';
import 'models.dart';

class DocDetailPage extends ConsumerStatefulWidget {
  const DocDetailPage({super.key, required this.kbId, required this.docId});

  final String kbId;
  final String docId;

  @override
  ConsumerState<DocDetailPage> createState() => _DocDetailPageState();
}

class _DocDetailPageState extends ConsumerState<DocDetailPage> {
  static const _pageSize = 50;

  KbDocument? _doc;
  String? _docError;
  bool _loadingDoc = true;
  bool _docActionBusy = false;

  List<ChunkInfo> _chunks = const [];
  int _chunkTotal = 0;
  int _chunkPage = 1;
  int _chunkRequestId = 0;
  String? _chunkError;
  bool _loadingChunks = true;
  final Set<String> _togglingIds = {};

  @override
  void initState() {
    super.initState();
    _loadDoc();
    _loadChunks();
  }

  void _showError(Object error) {
    ScaffoldMessenger.of(context)
        .showSnackBar(SnackBar(content: Text(kbErrorMessage(error))));
  }

  Future<void> _loadDoc() async {
    setState(() {
      _loadingDoc = true;
      _docError = null;
    });
    try {
      final doc = await ref.read(kbRepositoryProvider).getDocument(widget.docId);
      if (!mounted) return;
      setState(() {
        _doc = doc;
        _loadingDoc = false;
        _docError = null;
      });
    } catch (e) {
      if (!mounted) return;
      setState(() {
        _loadingDoc = false;
        _docError = kbErrorMessage(e);
      });
    }
  }

  Future<void> _loadChunks() async {
    setState(() {
      _loadingChunks = true;
      _chunkError = null;
    });
    final requestId = ++_chunkRequestId;
    try {
      final repo = ref.read(kbRepositoryProvider);
      var page = await repo.listChunks(
        widget.docId,
        page: _chunkPage,
        size: _pageSize,
      );
      if (!mounted || requestId != _chunkRequestId) return;
      if (page.list.isEmpty && _chunkPage > 1 && page.total > 0) {
        final last = (page.total + _pageSize - 1) ~/ _pageSize;
        _chunkPage = last < _chunkPage ? last : _chunkPage - 1;
        page = await repo.listChunks(
          widget.docId,
          page: _chunkPage,
          size: _pageSize,
        );
        if (!mounted || requestId != _chunkRequestId) return;
      }
      final sorted = List.of(page.list)
        ..sort((a, b) => a.ordinal.compareTo(b.ordinal));
      setState(() {
        _chunks = sorted;
        _chunkTotal = page.total;
        _loadingChunks = false;
        _chunkError = null;
      });
    } catch (e) {
      if (!mounted || requestId != _chunkRequestId) return;
      setState(() {
        _loadingChunks = false;
        _chunkError = kbErrorMessage(e);
      });
    }
  }

  int get _pageCount =>
      _chunkTotal <= 0 ? 1 : (_chunkTotal + _pageSize - 1) ~/ _pageSize;

  void _goPage(int page) {
    if (_loadingChunks || page == _chunkPage) return;
    setState(() => _chunkPage = page);
    _loadChunks();
  }

  int _impactCount(KbDocument doc) => _chunkTotal > 0 ? _chunkTotal : doc.chunkCount;

  Future<void> _retryDoc(KbDocument doc) async {
    if (_docActionBusy) return;
    final confirmed = await showDestructiveConfirm(
      context,
      title: '重试文档',
      content:
          '确定重试文档「${doc.title}」吗？将重新处理该文档（共 ${_impactCount(doc)} 个分块）。',
      confirmLabel: '重试',
      confirmKey: const Key('doc_retry_confirm'),
      cancelKey: const Key('doc_retry_cancel'),
    );
    if (!confirmed || !mounted) return;
    await _runDocAction(
      () => ref.read(kbRepositoryProvider).retryDocument(widget.docId),
    );
  }

  Future<void> _reindexDoc(KbDocument doc) async {
    if (_docActionBusy) return;
    final confirmed = await showDestructiveConfirm(
      context,
      title: '重建文档索引',
      content:
          '确定重建文档「${doc.title}」的索引吗？将重新分块并生成向量（共 ${_impactCount(doc)} 个分块）。',
      confirmLabel: '重建',
      confirmKey: const Key('doc_reindex_confirm'),
      cancelKey: const Key('doc_reindex_cancel'),
    );
    if (!confirmed || !mounted) return;
    await _runDocAction(
      () => ref.read(kbRepositoryProvider).reindexDocument(widget.docId),
    );
  }

  Future<void> _runDocAction(Future<KbDocument> Function() action) async {
    setState(() => _docActionBusy = true);
    try {
      final updated = await action();
      if (!mounted) return;
      setState(() {
        _doc = updated;
        _docActionBusy = false;
      });
      await _loadChunks();
    } catch (e) {
      if (!mounted) return;
      setState(() => _docActionBusy = false);
      _showError(e);
    }
  }

  Future<void> _toggleChunk(ChunkInfo chunk, bool enabled) async {
    if (_togglingIds.contains(chunk.id)) return;
    setState(() => _togglingIds.add(chunk.id));
    try {
      final updated = await ref
          .read(kbRepositoryProvider)
          .setChunkEnabled(chunk.id, enabled: enabled);
      if (!mounted) return;
      setState(() {
        _togglingIds.remove(chunk.id);
        _chunks = [
          for (final c in _chunks)
            if (c.id == chunk.id) updated else c,
        ];
      });
    } catch (e) {
      if (!mounted) return;
      setState(() => _togglingIds.remove(chunk.id));
      _showError(e);
    }
  }

  Future<void> _editChunk(ChunkInfo chunk) async {
    final outcome = await showModalBottomSheet<ChunkEditOutcome>(
      context: context,
      isScrollControlled: true,
      enableDrag: false,
      builder: (_) => ChunkEditSheet(chunk: chunk),
    );
    if (!mounted || outcome == null) return;
    final updated = outcome.chunk;
    if (outcome.reload || updated == null) {
      await _loadChunks();
      return;
    }
    setState(() {
      _chunks = [
        for (final c in _chunks)
          if (c.id == updated.id) updated else c,
      ];
    });
  }

  Future<void> _deleteChunk(ChunkInfo chunk) async {
    final isLast = _chunkTotal == 1 || (_chunkTotal <= 1 && _chunks.length == 1);
    final content = [
      '确定删除该分块吗？',
      '内容：${chunkPreview(chunk.content)}',
      '检索与引用将不再包含该块。',
      if (isLast) '该文档将不再可被检索。',
    ].join('\n');
    final confirmed = await showDestructiveConfirm(
      context,
      title: '删除分块',
      content: content,
      confirmKey: const Key('chunk_delete_confirm'),
      cancelKey: const Key('chunk_delete_cancel'),
    );
    if (!confirmed || !mounted) return;
    try {
      await ref.read(kbRepositoryProvider).deleteChunk(chunk.id);
      if (!mounted) return;
      setState(() {
        _chunks = [
          for (final c in _chunks)
            if (c.id != chunk.id) c,
        ];
        _chunkTotal = _chunkTotal > 0 ? _chunkTotal - 1 : 0;
      });
      await _loadChunks();
    } catch (e) {
      if (!mounted) return;
      _showError(e);
    }
  }

  Future<void> _addChunk() async {
    final created = await showModalBottomSheet<ChunkInfo>(
      context: context,
      isScrollControlled: true,
      enableDrag: false,
      builder: (_) => ChunkCreateSheet(docId: widget.docId),
    );
    if (!mounted || created == null) return;
    await _loadChunks();
  }

  void _openRetrievalTest() {
    context.push('/kbs/${widget.kbId}/retrieval-test');
  }

  @override
  Widget build(BuildContext context) {
    return Scaffold(
      appBar: AppBar(title: const Text('文档详情')),
      body: _buildBody(context),
    );
  }

  Widget _buildBody(BuildContext context) {
    if (_loadingDoc && _doc == null) {
      return const Center(child: CircularProgressIndicator());
    }
    if (_docError != null && _doc == null) {
      return Center(
        child: Column(
          mainAxisSize: MainAxisSize.min,
          children: [
            Text(_docError!),
            const SizedBox(height: 12),
            OutlinedButton(
              key: const Key('doc_detail_reload'),
              onPressed: () {
                _loadDoc();
                _loadChunks();
              },
              child: const Text('重试'),
            ),
          ],
        ),
      );
    }
    final doc = _doc;
    if (doc == null) return const SizedBox.shrink();
    return ListView(
      padding: const EdgeInsets.fromLTRB(16, 12, 16, 32),
      children: [
        _buildHeader(context, doc),
        const SizedBox(height: 12),
        Row(
          children: [
            Expanded(
              child: Text(
                '分块（$_chunkTotal）',
                style: Theme.of(context).textTheme.titleSmall,
              ),
            ),
            OutlinedButton.icon(
              key: const Key('chunk_add_button'),
              onPressed: _addChunk,
              icon: const Icon(Icons.add, size: 18),
              label: const Text('新增分块'),
            ),
          ],
        ),
        const SizedBox(height: 4),
        ..._buildChunks(context),
        if (_pageCount > 1) _buildPagination(context),
      ],
    );
  }

  Widget _buildHeader(BuildContext context, KbDocument doc) {
    final scheme = Theme.of(context).colorScheme;
    final statusColor = switch (doc.status) {
      3 => Colors.green.shade700,
      4 => scheme.error,
      _ => scheme.primary,
    };
    return Card(
      margin: EdgeInsets.zero,
      child: Padding(
        padding: const EdgeInsets.all(12),
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.start,
          children: [
            Row(
              children: [
                Expanded(
                  child: Text(
                    doc.title.isEmpty ? '未命名文档' : doc.title,
                    key: const Key('doc_detail_title'),
                    style: Theme.of(context).textTheme.titleMedium,
                  ),
                ),
                const SizedBox(width: 8),
                Text(
                  doc.statusLabel,
                  key: const Key('doc_detail_status'),
                  style: TextStyle(
                    color: statusColor,
                    fontWeight: FontWeight.w600,
                  ),
                ),
              ],
            ),
            if (doc.error.isNotEmpty)
              Padding(
                padding: const EdgeInsets.only(top: 4),
                child: Text(
                  doc.error,
                  key: const Key('doc_detail_error'),
                  style: TextStyle(color: scheme.error, fontSize: 12),
                ),
              ),
            const SizedBox(height: 8),
            Wrap(
              spacing: 8,
              runSpacing: 4,
              children: [
                if (doc.isFailed)
                  TextButton(
                    key: const Key('doc_retry_button'),
                    onPressed:
                        _docActionBusy ? null : () => _retryDoc(doc),
                    child: const Text('重试'),
                  ),
                TextButton(
                  key: const Key('doc_reindex_button'),
                  onPressed: _docActionBusy ? null : () => _reindexDoc(doc),
                  child: const Text('重建索引'),
                ),
                OutlinedButton(
                  key: const Key('doc_retrieval_test_button'),
                  onPressed: _openRetrievalTest,
                  child: const Text('检索测试'),
                ),
              ],
            ),
          ],
        ),
      ),
    );
  }

  List<Widget> _buildChunks(BuildContext context) {
    if (_loadingChunks) {
      return const [
        Padding(
          padding: EdgeInsets.symmetric(vertical: 32),
          child: Center(child: CircularProgressIndicator()),
        ),
      ];
    }
    if (_chunkError != null) {
      return [
        const SizedBox(height: 24),
        Center(child: Text(_chunkError!)),
        const SizedBox(height: 12),
        Center(
          child: OutlinedButton(
            key: const Key('chunk_list_retry'),
            onPressed: _loadChunks,
            child: const Text('重试'),
          ),
        ),
      ];
    }
    if (_chunks.isEmpty) {
      return const [
        Padding(
          padding: EdgeInsets.symmetric(vertical: 32),
          child: Center(child: Text('暂无分块')),
        ),
      ];
    }
    return [
      for (final chunk in _chunks)
        ChunkTile(
          chunk: chunk,
          toggling: _togglingIds.contains(chunk.id),
          onToggle: (value) => _toggleChunk(chunk, value),
          onEdit: () => _editChunk(chunk),
          onDelete: () => _deleteChunk(chunk),
        ),
    ];
  }

  Widget _buildPagination(BuildContext context) {
    return Row(
      mainAxisAlignment: MainAxisAlignment.center,
      children: [
        TextButton(
          key: const Key('chunk_page_prev'),
          onPressed: _chunkPage > 1 && !_loadingChunks
              ? () => _goPage(_chunkPage - 1)
              : null,
          child: const Text('上一页'),
        ),
        Padding(
          padding: const EdgeInsets.symmetric(horizontal: 8),
          child: Text('第 $_chunkPage / $_pageCount 页'),
        ),
        TextButton(
          key: const Key('chunk_page_next'),
          onPressed: _chunkPage < _pageCount && !_loadingChunks
              ? () => _goPage(_chunkPage + 1)
              : null,
          child: const Text('下一页'),
        ),
      ],
    );
  }
}
