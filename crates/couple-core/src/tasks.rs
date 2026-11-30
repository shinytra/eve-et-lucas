//! Tâches communes, stockées dans un document Automerge.
//!
//! Même principe que les notes : la racine est une table `id -> Task`, chaque
//! tâche a un identifiant unique (UUID v4) et deux appareils qui ajoutent des
//! tâches en même temps ne se gênent pas. Si les deux modifient le même champ
//! de la même tâche (par exemple l'un la coche pendant que l'autre la décoche),
//! Automerge garde une seule valeur, la même partout. Une suppression
//! l'emporte sur une modification faite en même temps.

use automerge::{transaction::Transactable, AutoCommit, ReadDoc, ROOT};
use autosurgeon::{hydrate_prop, reconcile_prop, Hydrate, Reconcile};
use serde::{Deserialize, Serialize};

use crate::{sync::Syncable, Error, Result};

/// Longueur maximale du titre d'une tâche, en caractères.
pub const MAX_TITLE: usize = 200;

/// Longueur maximale du nom d'un groupe de tâches, en caractères.
pub const MAX_GROUP: usize = 40;

/// Durée estimée maximale d'une tâche : 24 h, en minutes.
pub const MAX_DURATION_MIN: u32 = 24 * 60;

/// Une tâche commune.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Hydrate, Reconcile)]
pub struct Task {
    pub id: String,
    pub title: String,
    /// Prénom de la personne qui a créé la tâche.
    pub author: String,
    /// Qui doit la faire : un prénom, ou vide pour « tous les deux ».
    pub assignee: String,
    /// Échéance du rappel (millisecondes Unix), ou aucune.
    pub due_at: Option<i64>,
    pub done: bool,
    /// Qui l'a cochée (vide si elle n'est pas faite).
    pub done_by: String,
    pub done_at: Option<i64>,
    pub created_at: i64,
    pub updated_at: i64,
    /// Nom du groupe (« Travail »…), ou aucun. Un simple texte : deux appareils
    /// qui écrivent le même nom se retrouvent dans le même groupe, sans liste à
    /// fusionner. `Option` pour relire les tâches créées avant les groupes.
    #[autosurgeon(missing = "Default::default")]
    pub group: Option<String>,
    /// Durée estimée en minutes, ou aucune (même raison pour l'`Option`).
    #[autosurgeon(missing = "Default::default")]
    pub duration_min: Option<u32>,
    /// Répétition (`quotidien` ou `hebdo:1,3,5`, voir [`Repeat`]), ou aucune.
    /// Une tâche qui se répète n'est jamais « faite » : la cocher repousse son
    /// heure prévue à la prochaine fois.
    #[autosurgeon(missing = "Default::default")]
    pub repeat: Option<String>,
}

impl Task {
    /// Vrai si la tâche se répète (valeur de répétition lisible et heure prévue).
    pub fn repeats(&self) -> bool {
        self.due_at.is_some() && self.repeat.as_deref().and_then(Repeat::parse).is_some()
    }
}

/// Réglages d'une tâche programmée (tout sauf le titre et l'auteur).
#[derive(Debug, Clone, Copy, Default)]
pub struct TaskPlan<'a> {
    /// Qui doit la faire (vide = tous les deux).
    pub assignee: &'a str,
    /// Heure prévue, aussi celle du rappel.
    pub due_at: Option<i64>,
    /// Nom du groupe (vide = aucun).
    pub group: &'a str,
    /// Durée estimée en minutes.
    pub duration_min: Option<u32>,
    /// Répétition : vide, `quotidien` ou `hebdo:1,3,5`.
    pub repeat: &'a str,
}

const MIN_MS: i64 = 60_000;
const DAY_MS: i64 = 24 * 60 * MIN_MS;
/// Deux coches d'une tâche répétée plus proches que ça comptent pour une seule.
const DOUBLE_CHECK_MS: i64 = 5 * MIN_MS;

/// Décalage du fuseau local par rapport à UTC, en minutes, à un instant donné
/// (millisecondes Unix). Le cœur ne connaît pas de fuseau : l'appli le fournit.
pub type Offset<'a> = &'a dyn Fn(i64) -> i32;

/// Pas de décalage (tests, ou appareil en UTC).
pub fn utc(_: i64) -> i32 {
    0
}

/// Répétition d'une tâche.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Repeat {
    /// Tous les jours.
    Daily,
    /// Certains jours de la semaine : 1 = lundi … 7 = dimanche, triés, sans doublon.
    Weekly(Vec<u8>),
}

impl Repeat {
    /// Relit une valeur enregistrée ; `None` si elle est illisible (écrite par
    /// une version plus récente, par exemple) : la tâche ne se répète alors pas.
    pub fn parse(value: &str) -> Option<Repeat> {
        let value = value.trim();
        if value == "quotidien" {
            return Some(Repeat::Daily);
        }
        let days = value.strip_prefix("hebdo:")?;
        let mut parsed = Vec::new();
        for part in days.split(',') {
            let day: u8 = part.trim().parse().ok()?;
            if !(1..=7).contains(&day) {
                return None;
            }
            parsed.push(day);
        }
        parsed.sort_unstable();
        parsed.dedup();
        match parsed.len() {
            0 => None,
            7 => Some(Repeat::Daily),
            _ => Some(Repeat::Weekly(parsed)),
        }
    }

    /// Valeur enregistrée.
    pub fn value(&self) -> String {
        match self {
            Repeat::Daily => "quotidien".to_owned(),
            Repeat::Weekly(days) => {
                let days: Vec<String> = days.iter().map(u8::to_string).collect();
                format!("hebdo:{}", days.join(","))
            }
        }
    }

    fn allows(&self, weekday: u8) -> bool {
        match self {
            Repeat::Daily => true,
            Repeat::Weekly(days) => days.contains(&weekday),
        }
    }

    /// Prochaine heure prévue : la première occurrence, à la même heure locale
    /// que `due_at`, strictement après `due_at` et après `now_ms` (cocher en
    /// avance passe à la fois suivante, cocher en retard saute les fois ratées).
    pub fn next_after(&self, due_at: i64, now_ms: i64, offset: Offset<'_>) -> i64 {
        let local = |t: i64| t + i64::from(offset(t)) * MIN_MS;
        let to_utc = |local_ms: i64| {
            let guess = local_ms - i64::from(offset(local_ms)) * MIN_MS;
            local_ms - i64::from(offset(guess)) * MIN_MS
        };
        let base = due_at.max(now_ms);
        let time_of_day = local(due_at).rem_euclid(DAY_MS);
        let first_day = local(base).div_euclid(DAY_MS);
        for day in first_day..=first_day + 8 {
            // Le 1er janvier 1970 était un jeudi (4).
            let weekday = u8::try_from((day + 3).rem_euclid(7) + 1).unwrap_or(1);
            if !self.allows(weekday) {
                continue;
            }
            let candidate = to_utc(day * DAY_MS + time_of_day);
            if candidate > base {
                return candidate;
            }
        }
        base + DAY_MS
    }
}

/// Le document des tâches communes. Comme pour [`crate::NotesDoc`], `Clone`
/// garde l'identifiant d'appareil : utiliser [`TasksDoc::fork`] pour simuler
/// un autre appareil.
#[derive(Debug, Default, Clone)]
pub struct TasksDoc {
    doc: AutoCommit,
}

impl TasksDoc {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn load(bytes: &[u8]) -> Result<Self> {
        Ok(Self {
            doc: AutoCommit::load(bytes)?,
        })
    }

    pub fn fork(&mut self) -> Self {
        Self {
            doc: self.doc.fork(),
        }
    }

    pub fn save(&mut self) -> Vec<u8> {
        self.doc.save()
    }

    /// Toutes les tâches lisibles : d'abord celles à faire (échéance la plus
    /// proche en premier, puis sans échéance, de la plus récente à la plus
    /// ancienne), puis celles faites (la dernière cochée en premier).
    pub fn list(&self) -> Vec<Task> {
        let mut tasks: Vec<Task> = self
            .doc
            .keys(ROOT)
            .filter_map(|id| self.read(&id))
            .collect();
        tasks.sort_by(|a, b| {
            a.done
                .cmp(&b.done)
                .then_with(|| {
                    if a.done {
                        b.done_at.cmp(&a.done_at)
                    } else {
                        // `None` après toutes les échéances.
                        let key = |t: &Task| (t.due_at.is_none(), t.due_at);
                        key(a)
                            .cmp(&key(b))
                            .then_with(|| b.created_at.cmp(&a.created_at))
                    }
                })
                .then_with(|| a.id.cmp(&b.id))
        });
        tasks
    }

    /// Nombre d'entrées du document qui ne sont pas des tâches valides.
    pub fn unreadable_count(&self) -> usize {
        self.doc
            .keys(ROOT)
            .filter(|id| self.read(id).is_none())
            .count()
    }

    fn read(&self, key: &str) -> Option<Task> {
        hydrate_prop::<_, Task, _, _>(&self.doc, ROOT, key)
            .ok()
            .filter(|task| task.id == key)
    }

    pub fn get(&self, id: &str) -> Result<Task> {
        self.read(id)
            .ok_or_else(|| Error::TaskNotFound(id.to_owned()))
    }

    /// Ajoute une tâche sans groupe, durée ni répétition et la renvoie.
    pub fn add(
        &mut self,
        author: &str,
        title: &str,
        assignee: &str,
        due_at: Option<i64>,
        now_ms: i64,
    ) -> Result<Task> {
        let plan = TaskPlan {
            assignee,
            due_at,
            ..TaskPlan::default()
        };
        self.add_planned(author, title, &plan, now_ms)
    }

    /// Ajoute une tâche programmée (groupe, durée estimée, répétition).
    pub fn add_planned(
        &mut self,
        author: &str,
        title: &str,
        plan: &TaskPlan<'_>,
        now_ms: i64,
    ) -> Result<Task> {
        let title = clean_title(title)?;
        let (group, duration_min, repeat) = clean_plan(plan)?;
        let author = author.trim();
        if author.is_empty() {
            return Err(Error::MissingAuthor);
        }
        let task = Task {
            id: uuid::Uuid::new_v4().to_string(),
            title,
            author: author.to_owned(),
            assignee: plan.assignee.trim().to_owned(),
            due_at: plan.due_at,
            done: false,
            done_by: String::new(),
            done_at: None,
            created_at: now_ms,
            updated_at: now_ms,
            group,
            duration_min,
            repeat,
        };
        reconcile_prop(&mut self.doc, ROOT, task.id.as_str(), &task)?;
        Ok(task)
    }

    /// Modifie le titre, la personne et l'échéance d'une tâche ; son groupe,
    /// sa durée et sa répétition sont gardés (voir [`TasksDoc::update_planned`]).
    pub fn update(
        &mut self,
        id: &str,
        title: &str,
        assignee: &str,
        due_at: Option<i64>,
        now_ms: i64,
    ) -> Result<Task> {
        let task = self.get(id)?;
        let group = task.group.clone().unwrap_or_default();
        // Sans heure prévue, une tâche ne peut plus se répéter.
        let repeat = match due_at {
            Some(_) => task.repeat.clone().unwrap_or_default(),
            None => String::new(),
        };
        let plan = TaskPlan {
            assignee,
            due_at,
            group: &group,
            duration_min: task.duration_min,
            repeat: &repeat,
        };
        self.update_planned(id, title, &plan, now_ms)
    }

    /// Modifie tout ce qu'on peut régler sur une tâche.
    pub fn update_planned(
        &mut self,
        id: &str,
        title: &str,
        plan: &TaskPlan<'_>,
        now_ms: i64,
    ) -> Result<Task> {
        let title = clean_title(title)?;
        let mut task = self.get(id)?;
        // Une répétition illisible (écrite par une version plus récente) que
        // l'on renvoie telle quelle est gardée au lieu d'être refusée.
        let wanted = plan.repeat.trim();
        let (group, duration_min, repeat) = if !wanted.is_empty()
            && task.repeat.as_deref() == Some(wanted)
            && Repeat::parse(wanted).is_none()
        {
            (
                clean_group(plan.group)?,
                clean_duration(plan.duration_min)?,
                task.repeat.clone(),
            )
        } else {
            clean_plan(plan)?
        };
        task.title = title;
        task.assignee = plan.assignee.trim().to_owned();
        task.due_at = plan.due_at;
        task.group = group;
        task.duration_min = duration_min;
        if repeat.is_some() {
            // Une tâche qui se répète n'est jamais « faite ».
            task.done = false;
        }
        task.repeat = repeat;
        task.updated_at = now_ms;
        reconcile_prop(&mut self.doc, ROOT, id, &task)?;
        Ok(task)
    }

    /// Coche (ou décoche) une tâche. Une tâche qui se répète n'est jamais
    /// « faite » : la cocher note qui l'a faite et quand, et repousse son heure
    /// prévue à la prochaine fois (`offset` : fuseau de l'appareil) ; la décocher
    /// ne change rien.
    pub fn set_done(
        &mut self,
        id: &str,
        done: bool,
        by: &str,
        now_ms: i64,
        offset: Offset<'_>,
    ) -> Result<Task> {
        let mut task = self.get(id)?;
        if let (true, Some(due_at)) = (task.repeats(), task.due_at) {
            if !done {
                return Ok(task);
            }
            let by = by.trim();
            if by.is_empty() {
                return Err(Error::MissingAuthor);
            }
            // Même coche rejouée (action du widget non confirmée) ou double coche
            // à quelques minutes d'intervalle : l'occurrence n'est comptée qu'une fois.
            if task
                .done_at
                .is_some_and(|last| (0..DOUBLE_CHECK_MS).contains(&(now_ms - last)))
            {
                return Ok(task);
            }
            let repeat = task.repeat.as_deref().and_then(Repeat::parse);
            if let Some(repeat) = repeat {
                task.due_at = Some(repeat.next_after(due_at, now_ms, offset));
            }
            task.done = false;
            task.done_by = by.to_owned();
            task.done_at = Some(now_ms);
            task.updated_at = now_ms;
            reconcile_prop(&mut self.doc, ROOT, id, &task)?;
            return Ok(task);
        }
        task.done = done;
        if done {
            let by = by.trim();
            if by.is_empty() {
                return Err(Error::MissingAuthor);
            }
            task.done_by = by.to_owned();
            task.done_at = Some(now_ms);
        } else {
            task.done_by = String::new();
            task.done_at = None;
        }
        task.updated_at = now_ms;
        reconcile_prop(&mut self.doc, ROOT, id, &task)?;
        Ok(task)
    }

    pub fn delete(&mut self, id: &str) -> Result<()> {
        if self.doc.get(ROOT, id)?.is_none() {
            return Err(Error::TaskNotFound(id.to_owned()));
        }
        self.doc.delete(ROOT, id)?;
        Ok(())
    }

    /// Tâches à faire dont l'échéance est passée : ce sont celles pour
    /// lesquelles l'appli doit afficher un rappel.
    pub fn due(&self, now_ms: i64) -> Vec<Task> {
        self.list()
            .into_iter()
            .filter(|t| !t.done && t.due_at.is_some_and(|due| due <= now_ms))
            .collect()
    }

    /// Tâches à faire dont l'échéance est encore à venir.
    pub fn upcoming(&self, now_ms: i64) -> Vec<Task> {
        self.list()
            .into_iter()
            .filter(|t| !t.done && t.due_at.is_some_and(|due| due > now_ms))
            .collect()
    }

    /// Noms des groupes utilisés, sans doublon, triés sans tenir compte de la
    /// casse (pour proposer les noms déjà pris).
    pub fn groups(&self) -> Vec<String> {
        let mut groups: Vec<String> = self.list().into_iter().filter_map(|t| t.group).collect();
        groups.sort_by_key(|g| (g.to_lowercase(), g.clone()));
        groups.dedup();
        groups
    }

    pub fn merge(&mut self, other: &mut TasksDoc) -> Result<()> {
        self.doc.merge(&mut other.doc)?;
        Ok(())
    }
}

impl Syncable for TasksDoc {
    fn automerge(&mut self) -> &mut AutoCommit {
        &mut self.doc
    }
}

fn clean_title(title: &str) -> Result<String> {
    let title = title.trim();
    if title.is_empty() {
        return Err(Error::EmptyTask);
    }
    if title.chars().count() > MAX_TITLE {
        return Err(Error::TaskTooLong(MAX_TITLE));
    }
    Ok(title.to_owned())
}

/// Nom de groupe nettoyé : espaces en trop retirés, vide = aucun groupe.
fn clean_group(group: &str) -> Result<Option<String>> {
    let group = group.split_whitespace().collect::<Vec<_>>().join(" ");
    if group.is_empty() {
        return Ok(None);
    }
    if group.chars().count() > MAX_GROUP {
        return Err(Error::TaskGroupTooLong(MAX_GROUP));
    }
    Ok(Some(group))
}

/// Groupe, durée et répétition nettoyés. Une répétition demande une heure prévue.
fn clean_plan(plan: &TaskPlan<'_>) -> Result<(Option<String>, Option<u32>, Option<String>)> {
    let repeat = clean_repeat(plan.repeat)?;
    if repeat.is_some() && plan.due_at.is_none() {
        return Err(Error::TaskRepeatNeedsDue);
    }
    Ok((
        clean_group(plan.group)?,
        clean_duration(plan.duration_min)?,
        repeat,
    ))
}

fn clean_repeat(repeat: &str) -> Result<Option<String>> {
    let repeat = repeat.trim();
    if repeat.is_empty() {
        return Ok(None);
    }
    Repeat::parse(repeat)
        .map(|r| Some(r.value()))
        .ok_or(Error::TaskRepeatInvalid)
}

fn clean_duration(duration_min: Option<u32>) -> Result<Option<u32>> {
    match duration_min {
        Some(minutes) if minutes == 0 || minutes > MAX_DURATION_MIN => {
            Err(Error::TaskDurationInvalid(MAX_DURATION_MIN))
        }
        other => Ok(other),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sync::tests::sync_pair;

    fn plan<'a>(due_at: Option<i64>, group: &'a str, duration_min: Option<u32>) -> TaskPlan<'a> {
        TaskPlan {
            due_at,
            group,
            duration_min,
            ..TaskPlan::default()
        }
    }

    #[test]
    fn add_update_done_delete() {
        let mut doc = TasksDoc::new();
        let task = doc
            .add("Lucas", " Sortir les poubelles ", "Eve", Some(100), 1)
            .unwrap();
        assert_eq!(task.title, "Sortir les poubelles");
        assert_eq!(task.assignee, "Eve");
        assert!(!task.done);
        assert_eq!(doc.list(), vec![task.clone()]);

        let updated = doc.update(&task.id, "Poubelles", "", None, 2).unwrap();
        assert_eq!(updated.assignee, "");
        assert_eq!(updated.due_at, None);
        assert_eq!(updated.created_at, 1);
        assert_eq!(doc.get(&task.id).unwrap(), updated);

        let done = doc.set_done(&task.id, true, "Eve", 3, &utc).unwrap();
        assert!(done.done);
        assert_eq!(done.done_by, "Eve");
        assert_eq!(done.done_at, Some(3));

        let undone = doc.set_done(&task.id, false, "Lucas", 4, &utc).unwrap();
        assert!(!undone.done);
        assert_eq!(undone.done_by, "");
        assert_eq!(undone.done_at, None);

        doc.delete(&task.id).unwrap();
        assert!(doc.list().is_empty());
        assert!(matches!(doc.get(&task.id), Err(Error::TaskNotFound(_))));
        assert!(matches!(doc.delete(&task.id), Err(Error::TaskNotFound(_))));
    }

    #[test]
    fn rejects_invalid_tasks() {
        let mut doc = TasksDoc::new();
        assert!(matches!(
            doc.add("Eve", "  ", "", None, 1),
            Err(Error::EmptyTask)
        ));
        assert!(matches!(
            doc.add(" ", "Courses", "", None, 1),
            Err(Error::MissingAuthor)
        ));
        let long = "a".repeat(MAX_TITLE + 1);
        assert!(matches!(
            doc.add("Eve", &long, "", None, 1),
            Err(Error::TaskTooLong(_))
        ));
        let task = doc.add("Eve", "Courses", "", None, 1).unwrap();
        assert!(matches!(
            doc.set_done(&task.id, true, "", 2, &utc),
            Err(Error::MissingAuthor)
        ));
    }

    #[test]
    fn list_order() {
        let mut doc = TasksDoc::new();
        let late = doc.add("Eve", "Plus tard", "", Some(500), 1).unwrap();
        let soon = doc.add("Eve", "Bientôt", "", Some(100), 2).unwrap();
        let old = doc.add("Eve", "Sans date, ancienne", "", None, 3).unwrap();
        let new = doc.add("Eve", "Sans date, récente", "", None, 4).unwrap();
        let done_first = doc.add("Eve", "Faite en premier", "", None, 5).unwrap();
        let done_last = doc.add("Eve", "Faite en dernier", "", None, 6).unwrap();
        doc.set_done(&done_first.id, true, "Eve", 7, &utc).unwrap();
        doc.set_done(&done_last.id, true, "Lucas", 8, &utc).unwrap();

        let ids: Vec<_> = doc.list().into_iter().map(|t| t.id).collect();
        assert_eq!(
            ids,
            vec![
                soon.id,
                late.id,
                new.id,
                old.id,
                done_last.id,
                done_first.id
            ]
        );
    }

    #[test]
    fn due_and_upcoming() {
        let mut doc = TasksDoc::new();
        let past = doc.add("Eve", "Passée", "", Some(100), 1).unwrap();
        let now = doc.add("Eve", "Maintenant", "", Some(200), 1).unwrap();
        let future = doc.add("Eve", "Future", "", Some(300), 1).unwrap();
        doc.add("Eve", "Sans date", "", None, 1).unwrap();
        let done = doc.add("Eve", "Faite", "", Some(50), 1).unwrap();
        doc.set_done(&done.id, true, "Eve", 2, &utc).unwrap();

        let ids = |tasks: Vec<Task>| tasks.into_iter().map(|t| t.id).collect::<Vec<_>>();
        assert_eq!(ids(doc.due(200)), vec![past.id, now.id]);
        assert_eq!(ids(doc.upcoming(200)), vec![future.id]);
    }

    #[test]
    fn survives_save_and_load() {
        let mut doc = TasksDoc::new();
        let task = doc.add("Lucas", "Pain", "Lucas", Some(42), 1).unwrap();
        let mut reloaded = TasksDoc::load(&doc.save()).unwrap();
        assert_eq!(reloaded.list(), vec![task]);
        // Une tâche sans échéance se relit aussi (champ `None`).
        let other = reloaded.add("Eve", "Lait", "", None, 2).unwrap();
        let again = TasksDoc::load(&reloaded.save()).unwrap();
        assert_eq!(again.get(&other.id).unwrap(), other);
    }

    #[test]
    fn concurrent_additions_are_kept() {
        let mut pc = TasksDoc::new();
        let mut phone = pc.fork();
        let a = pc.add("Lucas", "Réserver le resto", "", None, 1).unwrap();
        let b = phone
            .add("Eve", "Acheter des fleurs", "Lucas", None, 1)
            .unwrap();
        pc.merge(&mut phone).unwrap();
        phone.merge(&mut pc).unwrap();
        assert_eq!(pc.list(), phone.list());
        assert_eq!(pc.list().len(), 2);
        assert!(pc.get(&a.id).is_ok() && pc.get(&b.id).is_ok());
    }

    #[test]
    fn concurrent_done_and_edit_converge() {
        let mut pc = TasksDoc::new();
        let task = pc.add("Lucas", "Ménage", "", Some(10), 1).unwrap();
        let mut phone = pc.fork();
        pc.update(&task.id, "Ménage du salon", "", Some(10), 2)
            .unwrap();
        phone.set_done(&task.id, true, "Eve", 3, &utc).unwrap();
        pc.merge(&mut phone).unwrap();
        phone.merge(&mut pc).unwrap();
        assert_eq!(pc.list(), phone.list());
        // Champs différents : les deux modifications sont gardées.
        let merged = pc.get(&task.id).unwrap();
        assert_eq!(merged.title, "Ménage du salon");
        assert!(merged.done);
        assert_eq!(merged.done_by, "Eve");
    }

    #[test]
    fn concurrent_delete_wins_over_done() {
        let mut pc = TasksDoc::new();
        let task = pc.add("Lucas", "Vaisselle", "", None, 1).unwrap();
        let mut phone = pc.fork();
        pc.delete(&task.id).unwrap();
        phone.set_done(&task.id, true, "Eve", 2, &utc).unwrap();
        pc.merge(&mut phone).unwrap();
        phone.merge(&mut pc).unwrap();
        assert!(pc.list().is_empty());
        assert!(phone.list().is_empty());
    }

    #[test]
    fn unreadable_entry_is_ignored() {
        let mut doc = TasksDoc::new();
        let task = doc.add("Eve", "Courses", "", None, 1).unwrap();
        doc.doc.put(ROOT, "bizarre", "pas une tâche").unwrap();
        assert_eq!(doc.list(), vec![task]);
        assert_eq!(doc.unreadable_count(), 1);
    }

    #[test]
    fn syncs_with_protocol() {
        let mut pc = TasksDoc::new();
        let mut phone = TasksDoc::new();
        pc.add("Lucas", "Pain", "", Some(1_000), 1).unwrap();
        phone.add("Eve", "Lait", "Eve", None, 2).unwrap();
        sync_pair(&mut pc, &mut phone);
        assert_eq!(pc.list(), phone.list());
        assert_eq!(pc.list().len(), 2);
    }

    #[test]
    fn planned_tasks_keep_group_and_duration() {
        let mut doc = TasksDoc::new();
        let task = doc
            .add_planned(
                "Lucas",
                "Rapport",
                &plan(Some(100), "  Travail  ", Some(90)),
                1,
            )
            .unwrap();
        assert_eq!(task.group.as_deref(), Some("Travail"));
        assert_eq!(task.duration_min, Some(90));
        let reloaded = TasksDoc::load(&doc.save()).unwrap();
        assert_eq!(reloaded.get(&task.id).unwrap(), task);

        let edited = doc
            .update_planned(&task.id, "Rapport", &plan(Some(100), "Maison", None), 2)
            .unwrap();
        assert_eq!(edited.group.as_deref(), Some("Maison"));
        assert_eq!(edited.duration_min, None);
        // `update` ne touche ni au groupe ni à la durée ; groupe vide = aucun.
        let kept = doc.update(&task.id, "Rapport 2", "", None, 3).unwrap();
        assert_eq!(kept.group.as_deref(), Some("Maison"));
        let ungrouped = doc
            .update_planned(&task.id, "Rapport", &plan(None, " ", Some(5)), 4)
            .unwrap();
        assert_eq!(ungrouped.group, None);
    }

    #[test]
    fn rejects_invalid_group_and_duration() {
        let mut doc = TasksDoc::new();
        let long = "g".repeat(MAX_GROUP + 1);
        assert!(matches!(
            doc.add_planned("Eve", "A", &plan(None, &long, None), 1),
            Err(Error::TaskGroupTooLong(_))
        ));
        for minutes in [0, MAX_DURATION_MIN + 1] {
            assert!(matches!(
                doc.add_planned("Eve", "A", &plan(None, "", Some(minutes)), 1),
                Err(Error::TaskDurationInvalid(_))
            ));
        }
        assert!(doc
            .add_planned("Eve", "A", &plan(None, "", Some(MAX_DURATION_MIN)), 1)
            .is_ok());
        assert!(doc.list().len() == 1);
    }

    #[test]
    fn groups_are_listed_once() {
        let mut doc = TasksDoc::new();
        doc.add_planned("Eve", "A", &plan(None, "Travail", None), 1)
            .unwrap();
        doc.add_planned("Eve", "B", &plan(None, "Travail", None), 2)
            .unwrap();
        doc.add_planned("Eve", "C", &plan(None, "courses", None), 3)
            .unwrap();
        doc.add("Eve", "D", "", None, 4).unwrap();
        assert_eq!(doc.groups(), vec!["courses", "Travail"]);
    }

    /// Une tâche écrite avant les groupes (sans ces champs) reste lisible.
    #[test]
    fn old_tasks_without_new_fields_are_readable() {
        #[derive(Reconcile)]
        struct OldTask {
            id: String,
            title: String,
            author: String,
            assignee: String,
            due_at: Option<i64>,
            done: bool,
            done_by: String,
            done_at: Option<i64>,
            created_at: i64,
            updated_at: i64,
        }
        let mut doc = TasksDoc::new();
        let old = OldTask {
            id: "ancienne".into(),
            title: "Vieille tâche".into(),
            author: "Eve".into(),
            assignee: String::new(),
            due_at: None,
            done: false,
            done_by: String::new(),
            done_at: None,
            created_at: 1,
            updated_at: 1,
        };
        reconcile_prop(&mut doc.doc, ROOT, "ancienne", &old).unwrap();
        let task = doc.get("ancienne").unwrap();
        assert_eq!(task.group, None);
        assert_eq!(task.duration_min, None);
        assert_eq!(doc.unreadable_count(), 0);
    }

    #[test]
    fn concurrent_group_and_done_converge() {
        let mut pc = TasksDoc::new();
        let task = pc.add("Lucas", "Rapport", "", None, 1).unwrap();
        let mut phone = pc.fork();
        pc.update_planned(&task.id, "Rapport", &plan(None, "Travail", Some(60)), 2)
            .unwrap();
        phone.set_done(&task.id, true, "Eve", 3, &utc).unwrap();
        pc.merge(&mut phone).unwrap();
        phone.merge(&mut pc).unwrap();
        assert_eq!(pc.list(), phone.list());
        let merged = pc.get(&task.id).unwrap();
        assert!(merged.done);
        assert_eq!(merged.group.as_deref(), Some("Travail"));
        assert_eq!(merged.duration_min, Some(60));
    }

    const H: i64 = 3_600_000;
    const MIN_MS: i64 = 60_000;
    /// Lundi 5 janvier 1970 à 00:00 UTC (jour 4).
    const MONDAY: i64 = 4 * DAY_MS;

    fn recurring(doc: &mut TasksDoc, due_at: i64, repeat: &str) -> Task {
        let plan = TaskPlan {
            due_at: Some(due_at),
            repeat,
            ..TaskPlan::default()
        };
        doc.add_planned("Lucas", "Sport", &plan, 1).unwrap()
    }

    #[test]
    fn repeat_values_are_normalised() {
        assert_eq!(Repeat::parse("quotidien"), Some(Repeat::Daily));
        assert_eq!(
            Repeat::parse(" hebdo:5, 1,3,1 "),
            Some(Repeat::Weekly(vec![1, 3, 5]))
        );
        assert_eq!(Repeat::parse("hebdo:1,2,3,4,5,6,7"), Some(Repeat::Daily));
        assert_eq!(Repeat::Weekly(vec![2, 4]).value(), "hebdo:2,4");
        for bad in [
            "",
            "hebdo:",
            "hebdo:0",
            "hebdo:8",
            "hebdo:a",
            "mensuel",
            "Quotidien",
        ] {
            assert_eq!(Repeat::parse(bad), None, "{bad}");
        }
        let mut doc = TasksDoc::new();
        let task = recurring(&mut doc, MONDAY, "hebdo:3,1");
        assert_eq!(task.repeat.as_deref(), Some("hebdo:1,3"));
        let bad = TaskPlan {
            due_at: Some(MONDAY),
            repeat: "tous-les-2-jours",
            ..TaskPlan::default()
        };
        assert!(matches!(
            doc.add_planned("Eve", "A", &bad, 1),
            Err(Error::TaskRepeatInvalid)
        ));
        let no_due = TaskPlan {
            repeat: "quotidien",
            ..TaskPlan::default()
        };
        assert!(matches!(
            doc.add_planned("Eve", "A", &no_due, 1),
            Err(Error::TaskRepeatNeedsDue)
        ));
    }

    #[test]
    fn daily_task_moves_to_next_day_when_checked() {
        let mut doc = TasksDoc::new();
        // Lundi 18:00. Cochée lundi à 8:00 : prochaine fois mardi 18:00.
        let task = recurring(&mut doc, MONDAY + 18 * H, "quotidien");
        assert!(task.repeats());
        let early = doc
            .set_done(&task.id, true, "Eve", MONDAY + 8 * H, &utc)
            .unwrap();
        assert!(!early.done);
        assert_eq!(early.due_at, Some(MONDAY + DAY_MS + 18 * H));
        assert_eq!(early.done_by, "Eve");
        assert_eq!(early.done_at, Some(MONDAY + 8 * H));
        // Cochée avec trois jours de retard (jeudi 20:00) : prochaine fois vendredi 18:00.
        let late = doc
            .set_done(&task.id, true, "Lucas", MONDAY + 3 * DAY_MS + 20 * H, &utc)
            .unwrap();
        assert_eq!(late.due_at, Some(MONDAY + 4 * DAY_MS + 18 * H));
        // Décocher ne change rien.
        let same = doc
            .set_done(&task.id, false, "Lucas", MONDAY + 4 * DAY_MS, &utc)
            .unwrap();
        assert_eq!(same.due_at, late.due_at);
        assert_eq!(same.done_by, "Lucas");
        // Elle reste « à faire » pour les rappels.
        assert!(doc.due(MONDAY + 5 * DAY_MS).len() == 1);
    }

    #[test]
    fn weekly_task_skips_to_allowed_days() {
        let mut doc = TasksDoc::new();
        // Lundi 9:00, lundi + mercredi + vendredi.
        let task = recurring(&mut doc, MONDAY + 9 * H, "hebdo:1,3,5");
        let mut due = task.due_at.unwrap();
        let mut seen = Vec::new();
        for i in 0..4 {
            let t = doc.set_done(&task.id, true, "Eve", due, &utc).unwrap();
            due = t.due_at.unwrap();
            seen.push((due - MONDAY) / DAY_MS);
            assert_eq!((due - MONDAY) % DAY_MS, 9 * H, "tour {i}");
        }
        // Mercredi (2), vendredi (4), lundi suivant (7), mercredi suivant (9).
        assert_eq!(seen, vec![2, 4, 7, 9]);
        // Sans le lundi : un lundi coché le soir passe au mercredi.
        let other = recurring(&mut doc, MONDAY + 9 * H, "hebdo:3");
        let t = doc
            .set_done(&other.id, true, "Eve", MONDAY + 23 * H, &utc)
            .unwrap();
        assert_eq!(t.due_at, Some(MONDAY + 2 * DAY_MS + 9 * H));
    }

    #[test]
    fn repeat_follows_local_time_across_dst() {
        // Fuseau fictif : UTC+1 avant l'instant 5 jours, UTC+2 ensuite.
        let switch = MONDAY + 5 * DAY_MS;
        let offset = move |t: i64| if t < switch { 60 } else { 120 };
        let mut doc = TasksDoc::new();
        // Jeudi 18:00 locale (UTC+1) = 17:00 UTC.
        let due = MONDAY + 3 * DAY_MS + 17 * H;
        let task = recurring(&mut doc, due, "quotidien");
        let t1 = doc.set_done(&task.id, true, "Eve", due, &offset).unwrap();
        // Vendredi (avant le changement, samedi à minuit UTC) : 18:00 locale = 17:00 UTC.
        assert_eq!(t1.due_at, Some(due + DAY_MS));
        let t2 = doc
            .set_done(&task.id, true, "Eve", due + DAY_MS, &offset)
            .unwrap();
        // Samedi, après le changement : toujours 18:00 locale = 16:00 UTC.
        assert_eq!(t2.due_at, Some(due + 2 * DAY_MS - H));
    }

    #[test]
    fn concurrent_checks_of_a_recurring_task_converge() {
        let mut pc = TasksDoc::new();
        let task = recurring(&mut pc, MONDAY + 18 * H, "quotidien");
        let mut phone = pc.fork();
        pc.set_done(&task.id, true, "Lucas", MONDAY + 9 * H, &utc)
            .unwrap();
        phone
            .set_done(&task.id, true, "Eve", MONDAY + 10 * H, &utc)
            .unwrap();
        pc.merge(&mut phone).unwrap();
        phone.merge(&mut pc).unwrap();
        assert_eq!(pc.list(), phone.list());
        // Une seule fois repoussée, pas deux.
        let merged = pc.get(&task.id).unwrap();
        assert_eq!(merged.due_at, Some(MONDAY + DAY_MS + 18 * H));
        assert!(!merged.done);
    }

    #[test]
    fn unknown_repeat_from_a_newer_device_is_ignored() {
        let mut doc = TasksDoc::new();
        let task = recurring(&mut doc, MONDAY, "quotidien");
        let mut stored = doc.get(&task.id).unwrap();
        stored.repeat = Some("mensuel:15".into());
        reconcile_prop(&mut doc.doc, ROOT, task.id.as_str(), &stored).unwrap();
        assert!(!doc.get(&task.id).unwrap().repeats());
        let done = doc.set_done(&task.id, true, "Eve", MONDAY, &utc).unwrap();
        assert!(done.done);
        assert_eq!(done.due_at, Some(MONDAY));
    }

    #[test]
    fn update_keeps_the_repeat() {
        let mut doc = TasksDoc::new();
        let task = recurring(&mut doc, MONDAY + 9 * H, "hebdo:2");
        let t = doc
            .update(&task.id, "Sport du mardi", "Eve", Some(MONDAY + 10 * H), 5)
            .unwrap();
        assert_eq!(t.repeat.as_deref(), Some("hebdo:2"));
        let cleared = doc
            .update_planned(&task.id, "Sport", &plan(Some(MONDAY), "", None), 6)
            .unwrap();
        assert_eq!(cleared.repeat, None);
    }

    #[test]
    fn replayed_or_double_checks_count_once() {
        let mut doc = TasksDoc::new();
        let task = recurring(&mut doc, MONDAY + 18 * H, "quotidien");
        let at = MONDAY + 18 * H + 5 * MIN_MS;
        let first = doc.set_done(&task.id, true, "Eve", at, &utc).unwrap();
        assert_eq!(first.due_at, Some(MONDAY + DAY_MS + 18 * H));
        // Même action rejouée, ou autre appareil deux minutes plus tard.
        for later in [at, at + 2 * MIN_MS] {
            let again = doc.set_done(&task.id, true, "Lucas", later, &utc).unwrap();
            assert_eq!(again.due_at, first.due_at);
            assert_eq!(again.done_by, "Eve");
        }
        // Une heure après, c'est bien une autre fois.
        let next = doc
            .set_done(&task.id, true, "Lucas", at + 60 * MIN_MS, &utc)
            .unwrap();
        assert_eq!(next.due_at, Some(MONDAY + 2 * DAY_MS + 18 * H));
    }

    #[test]
    fn making_a_done_task_repeat_reopens_it() {
        let mut doc = TasksDoc::new();
        let task = doc.add("Eve", "Sport", "", Some(MONDAY), 1).unwrap();
        doc.set_done(&task.id, true, "Eve", MONDAY, &utc).unwrap();
        let plan = TaskPlan {
            due_at: Some(MONDAY + 18 * H),
            repeat: "quotidien",
            ..TaskPlan::default()
        };
        let t = doc
            .update_planned(&task.id, "Sport", &plan, MONDAY + H)
            .unwrap();
        assert!(!t.done && t.repeats());
        assert_eq!(doc.due(MONDAY + DAY_MS).len(), 1);
        // `update` sans heure prévue retire la répétition au lieu d'échouer.
        let t = doc
            .update(&task.id, "Sport", "", None, MONDAY + 2 * H)
            .unwrap();
        assert_eq!(t.repeat, None);
    }

    #[test]
    fn unreadable_repeat_is_kept_when_sent_back() {
        let mut doc = TasksDoc::new();
        let task = recurring(&mut doc, MONDAY, "quotidien");
        let mut stored = doc.get(&task.id).unwrap();
        stored.repeat = Some("mensuel:15".into());
        reconcile_prop(&mut doc.doc, ROOT, task.id.as_str(), &stored).unwrap();
        let plan = TaskPlan {
            due_at: Some(MONDAY),
            repeat: "mensuel:15",
            ..TaskPlan::default()
        };
        let t = doc
            .update_planned(&task.id, "Titre changé", &plan, 5)
            .unwrap();
        assert_eq!(t.repeat.as_deref(), Some("mensuel:15"));
        assert_eq!(t.title, "Titre changé");
        // Une autre valeur inconnue reste refusée.
        let bad = TaskPlan {
            repeat: "autre",
            ..plan
        };
        assert!(matches!(
            doc.update_planned(&task.id, "T", &bad, 6),
            Err(Error::TaskRepeatInvalid)
        ));
    }
}
