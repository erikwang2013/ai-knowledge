import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';

import 'kb_repository.dart';
import 'models.dart';

const _topKChoices = [3, 6, 10, 20];

class RetrievalTestPage extends ConsumerStatefulWidget {
  const RetrievalTestPage({super.key, required this.kbId});

  final String kbId;

  @override
  ConsumerState<RetrievalTestPage> createState() => _RetrievalTestPageState();
}

class _RetrievalTestPageState extends ConsumerState<RetrievalTestPage> {
  final _query = TextEditingController();
  int _topK = 6;
  bool _busy = false;
  String? _error;
  RetrievalTestResult? _result;

  @override
  void initState() {
    super.initState();
    _query.addListener(_onChanged);
  }

  void _onChanged() => setState(() {});

  @override
  void dispose() {
    _query.dispose();
    super.dispose();
  }

  bool get _canSubmit => !_busy && _query.text.trim().isNotEmpty;

  Future<void> _submit() async {
    if (!_canSubmit) return;
    FocusScope.of(context).unfocus();
    final query = _query.text.trim();
    setState(() {
      _busy = true;
      _error = null;
      _result = null;
    });
    try {
      final result = await ref
          .read(kbRepositoryProvider)
          .retrieveTest(widget.kbId, query: query, topK: _topK);
      if (!mounted) return;
      setState(() {
        _busy = false;
        _result = result;
      });
    } catch (e) {
      if (!mounted) return;
      setState(() {
        _busy = false;
        _error = kbErrorMessage(e);
      });
    }
  }

  @override
  Widget build(BuildContext context) {
    final result = _result;
    return Scaffold(
      appBar: AppBar(title: const Text('检索测试')),
      body: ListView(
        padding: const EdgeInsets.all(16),
        children: [
          TextField(
            key: const Key('retrieval_query_field'),
            controller: _query,
            enabled: !_busy,
            textInputAction: TextInputAction.search,
            onSubmitted: (_) => _submit(),
            decoration: const InputDecoration(
              labelText: '查询内容',
              hintText: '输入要检索的问题或关键词',
            ),
          ),
          const SizedBox(height: 12),
          Row(
            children: [
              const Text('Top K'),
              const SizedBox(width: 8),
              DropdownButton<int>(
                key: const Key('retrieval_top_k'),
                value: _topK,
                items: [
                  for (final k in _topKChoices)
                    DropdownMenuItem(value: k, child: Text('$k')),
                ],
                onChanged: _busy
                    ? null
                    : (value) {
                        if (value != null) setState(() => _topK = value);
                      },
              ),
              const Spacer(),
              FilledButton(
                key: const Key('retrieval_submit_button'),
                onPressed: _canSubmit ? _submit : null,
                child: Text(_busy ? '检索中…' : '检索'),
              ),
            ],
          ),
          if (_error != null) ...[
            const SizedBox(height: 16),
            Text(
              _error!,
              key: const Key('retrieval_error'),
              style: TextStyle(color: Theme.of(context).colorScheme.error),
            ),
          ],
          if (result != null) ..._buildResult(context, result),
        ],
      ),
    );
  }

  List<Widget> _buildResult(BuildContext context, RetrievalTestResult result) {
    final t = result.timings;
    return [
      const SizedBox(height: 16),
      Text(
        '耗时：embed ${t.embedMs} ms / search ${t.searchMs} ms / '
        'fetch ${t.fetchMs} ms / total ${t.totalMs} ms',
        key: const Key('retrieval_timings'),
        style: Theme.of(context).textTheme.bodySmall,
      ),
      const SizedBox(height: 8),
      if (result.results.isEmpty)
        const Padding(
          padding: EdgeInsets.symmetric(vertical: 32),
          child: Center(
            child: Text('未找到相关内容', key: Key('retrieval_empty')),
          ),
        )
      else
        for (final item in result.results) _buildCard(context, item),
    ];
  }

  Widget _buildCard(BuildContext context, RetrievalResult item) {
    final scheme = Theme.of(context).colorScheme;
    return Card(
      key: Key('retrieval_result_${item.chunkId}'),
      margin: const EdgeInsets.symmetric(vertical: 4),
      child: Padding(
        padding: const EdgeInsets.all(12),
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.start,
          children: [
            Row(
              children: [
                Expanded(
                  child: Text(
                    item.docTitle.isEmpty ? '未命名文档' : item.docTitle,
                    maxLines: 1,
                    overflow: TextOverflow.ellipsis,
                    style: Theme.of(context).textTheme.titleSmall,
                  ),
                ),
                const SizedBox(width: 8),
                Text(
                  item.score.toStringAsFixed(4),
                  key: Key('retrieval_score_${item.chunkId}'),
                  style: TextStyle(
                    color: scheme.primary,
                    fontWeight: FontWeight.w600,
                  ),
                ),
              ],
            ),
            if (item.headingPath.isNotEmpty)
              Padding(
                padding: const EdgeInsets.only(top: 2),
                child: Text(
                  item.headingPath,
                  style: Theme.of(context).textTheme.bodySmall,
                ),
              ),
            const SizedBox(height: 6),
            Text(
              item.content,
              maxLines: 6,
              overflow: TextOverflow.ellipsis,
            ),
          ],
        ),
      ),
    );
  }
}
