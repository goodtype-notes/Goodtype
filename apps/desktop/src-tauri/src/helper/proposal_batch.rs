#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BatchProposal {
    pub items: Vec<BatchItem>,
}
#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BatchItem {
    pub id: String,
    pub proposal_id: String,
    pub proposal_version: u64,
    pub page_id: String,
}

impl bridge::Bridge {
    async fn propose_batch(
        &self,
        args: Value,
        stamp: (u64, Option<Arc<CapturedRequestGrant>>),
    ) -> Result<Value, String> {
        let inputs = args["items"]
            .as_array()
            .filter(|v| !v.is_empty() && v.len() <= 20)
            .ok_or("invalid batch items")?;
        let summary = args["summary"]
            .as_str()
            .filter(|s| s.len() <= 4000)
            .ok_or("invalid summary")?
            .to_owned();
        {
            let state = self.helper.inner.lock().unwrap_or_else(|e| e.into_inner());
            let session = state.sessions.get(&self.id).ok_or("session ended")?;
            if session.proposals.len() + inputs.len() + 1 > 100 {
                return Err("limit: dismiss retained proposals before preparing a batch".into());
            }
        }
        let parent_id = random_hex(16)?;
        let mut children = Vec::new();
        for input in inputs {
            let tool = input["tool"].as_str().ok_or("missing batch tool")?;
            if !matches!(
                tool,
                "propose_blocks" | "propose_block_edit" | "propose_page_text_edit"
            ) {
                return Err("unsupported batch tool".into());
            }
            // Every batch item names an explicit stable destination, even the chat-origin page.
            if input["arguments"]["page"].as_str().is_none() {
                return Err("missing stable page ID".into());
            }
        }
        for input in inputs {
            match Box::pin(self.propose_inner(
                input["tool"].as_str().unwrap(),
                input["arguments"].clone(),
                stamp.clone(),
                true,
            ))
            .await
            {
                Ok(value) => children.push(value["id"].as_str().unwrap().to_owned()),
                Err(error) => {
                    let mut state = self.helper.inner.lock().unwrap_or_else(|e| e.into_inner());
                    if let Some(session) = state.sessions.get_mut(&self.id) {
                        for id in children {
                            session.proposals.remove(&id);
                        }
                    }
                    return Err(error);
                }
            }
        }
        let mut state = self.helper.inner.lock().unwrap_or_else(|e| e.into_inner());
        if !state.grant_current(&self.id, stamp.0, stamp.1.as_deref()) {
            return Err("changed: grant changed".into());
        }
        let session = state.sessions.get_mut(&self.id).ok_or("session ended")?;
        let mut proposal = session.proposals[&children[0]].clone();
        proposal.id = parent_id;
        proposal.status = "pending".into();
        proposal.summary = summary;
        proposal.kind = "batch".into();
        proposal.items.clear();
        proposal.files.clear();
        proposal.page_snapshot = None;
        proposal.dependencies.clear();
        proposal.managed_header = None;
        proposal.batch = Some(BatchProposal {
            items: children
                .iter()
                .enumerate()
                .map(|(i, id)| {
                    let p = &session.proposals[id];
                    BatchItem {
                        id: format!("item-{i}"),
                        proposal_id: id.clone(),
                        proposal_version: p.version,
                        page_id: p.page_id.clone(),
                    }
                })
                .collect(),
        });
        session
            .proposals
            .insert(proposal.id.clone(), proposal.clone());
        emit(self.app.as_ref(), &proposal);
        Ok(
            json!({"id":proposal.id,"status":proposal.status,"version":proposal.version,"batch":proposal.batch}),
        )
    }
}

pub fn apply_batch(
    helper: &Helper,
    app: Option<&tauri::AppHandle>,
    root: &std::path::Path,
    store: &mut crate::notebook::HistoryStore,
    active_page_id: &str,
    proposal: ProposalInsert,
    item_ids: Vec<String>,
) -> Result<storage::StructureHistoryResult, crate::notebook::NotebookError> {
    let invalid = |s: &str| storage::StorageError::InvalidNotebook(s.into());
    let mut state = helper.inner.lock().unwrap_or_else(|e| e.into_inner());
    let parent = find_mut(&mut state, &proposal.proposal_id)
        .map_err(|_| invalid("unknown batch"))?
        .clone();
    if parent.status != "pending"
        || parent.version != proposal.proposal_version
        || parent.batch.is_none()
    {
        return Err(invalid("batch changed or already applied").into());
    }
    let session = state
        .sessions
        .get(&parent.session_id)
        .ok_or_else(|| invalid("session ended"))?;
    if session.conversation.is_some() && session.request.is_none()
        || session
            .launch_cancelled
            .as_ref()
            .is_some_and(|c| c.load(std::sync::atomic::Ordering::SeqCst))
    {
        return Err(invalid("proposal authorization revoked").into());
    }
    if std::path::Path::new(&parent.root)
        .canonicalize()
        .map_err(storage::StorageError::from)?
        != root
    {
        return Err(invalid("wrong notebook").into());
    }
    let batch = parent.batch.as_ref().unwrap();
    let ids: std::collections::HashSet<_> = item_ids.iter().collect();
    if ids.is_empty()
        || ids.len() != item_ids.len()
        || ids
            .iter()
            .any(|id| !batch.items.iter().any(|i| &i.id == *id))
    {
        return Err(invalid("invalid batch selection").into());
    }
    let mut pages = std::collections::BTreeMap::<String, (NotebookSnapshot, ProposalBase)>::new();
    let mut applied = Vec::new();
    let mut targets = std::collections::HashSet::new();
    for item in batch.items.iter().filter(|i| ids.contains(&i.id)) {
        let p = session
            .proposals
            .get(&item.proposal_id)
            .ok_or_else(|| invalid("missing batch item"))?;
        if p.version != item.proposal_version
            || p.status != "batch_item"
            || p.page_id != item.page_id
            || p.root != parent.root
            || p.batch.is_some()
            || p.overflow
        {
            return Err(invalid("batch item changed or cannot be applied").into());
        }
        let current = storage::open_page(root, &p.page_id)?;
        storage::check_proposal_base(root, &current, &p.base)?;
        if p.kind == "page_text_edit" && !page_text_changes(p, root, &current).is_empty() {
            return Err(invalid("Page text dependencies changed").into());
        }
        for target in &p.items {
            if !targets.insert((p.page_id.clone(), target.object.fields().id.clone())) {
                return Err(invalid("overlapping batch edits").into());
            }
        }
        let (candidate, base) = pages
            .entry(p.page_id.clone())
            .or_insert_with(|| (current, p.base.clone()));
        base.objects.extend(p.base.objects.clone());
        apply(p, candidate).map_err(storage::StorageError::InvalidNotebook)?;
        applied.push(p.id.clone());
    }
    let history = store.structure.entry(root.to_path_buf()).or_default();
    let result =
        storage::commit_typst_batch(root, active_page_id, pages.into_values().collect(), history)?;
    for id in applied {
        let p = find_mut(&mut state, &id).unwrap();
        p.status = "inserted".into();
        emit(app, p);
    }
    let p = find_mut(&mut state, &parent.id).unwrap();
    p.status = "inserted".into();
    emit(app, p);
    crate::notebook::reobserve_after_structure(store, root, result)
}
