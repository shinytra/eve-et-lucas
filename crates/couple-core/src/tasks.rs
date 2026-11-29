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

    /// Ajoute une tâche sans groupe ni durée et la renvoie.
    pub fn add(
        &mut self,
        author: &str,
        title: &str,
        assignee: &str,
        due_at: Option<i64>,
        now_ms: i64,
    ) -> Result<Task> {
        self.add_planned(author, title, assignee, due_at, "", None, now_ms)
    }

    /// Ajoute une tâche programmée : `due_at` est l'heure prévue (et du
    /// rappel), `group` un nom de groupe (vide = aucun), `duration_min` le
    /// temps estimé.
    #[allow(clippy::too_many_arguments)]
    pub fn add_planned(
        &mut self,
        author: &str,
        title: &str,
        assignee: &str,
        due_at: Option<i64>,
        group: &str,
        duration_min: Option<u32>,
        now_ms: i64,
    ) -> Result<Task> {
        let title = clean_title(title)?;
        let group = clean_group(group)?;
        let duration_min = clean_duration(duration_min)?;
        let author = author.trim();
        if author.is_empty() {
            return Err(Error::MissingAuthor);
        }
        let task = Task {
            id: uuid::Uuid::new_v4().to_string(),
            title,
            author: author.to_owned(),
            assignee: assignee.trim().to_owned(),
            due_at,
            done: false,
            done_by: String::new(),
            done_at: None,
            created_at: now_ms,
            updated_at: now_ms,
            group,
            duration_min,
        };
        reconcile_prop(&mut self.doc, ROOT, task.id.as_str(), &task)?;
        Ok(task)
    }

    /// Modifie le titre, la personne et l'échéance d'une tâche ; son groupe et
    /// sa durée sont gardés (voir [`TasksDoc::update_planned`] pour les changer).
    pub fn update(
        &mut self,
        id: &str,
        title: &str,
        assignee: &str,
        due_at: Option<i64>,
        now_ms: i64,
    ) -> Result<Task> {
        let task = self.get(id)?;
        let group = task.group.unwrap_or_default();
        self.update_planned(
            id,
            title,
            assignee,
            due_at,
            &group,
            task.duration_min,
            now_ms,
        )
    }

    /// Modifie tout ce qu'on peut régler sur une tâche.
    #[allow(clippy::too_many_arguments)]
    pub fn update_planned(
        &mut self,
        id: &str,
        title: &str,
        assignee: &str,
        due_at: Option<i64>,
        group: &str,
        duration_min: Option<u32>,
        now_ms: i64,
    ) -> Result<Task> {
        let title = clean_title(title)?;
        let group = clean_group(group)?;
        let duration_min = clean_duration(duration_min)?;
        let mut task = self.get(id)?;
        task.title = title;
        task.assignee = assignee.trim().to_owned();
        task.due_at = due_at;
        task.group = group;
        task.duration_min = duration_min;
        task.updated_at = now_ms;
        reconcile_prop(&mut self.doc, ROOT, id, &task)?;
        Ok(task)
    }

    /// Coche (ou décoche) une tâche.
    pub fn set_done(&mut self, id: &str, done: bool, by: &str, now_ms: i64) -> Result<Task> {
        let mut task = self.get(id)?;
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

        let done = doc.set_done(&task.id, true, "Eve", 3).unwrap();
        assert!(done.done);
        assert_eq!(done.done_by, "Eve");
        assert_eq!(done.done_at, Some(3));

        let undone = doc.set_done(&task.id, false, "Lucas", 4).unwrap();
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
            doc.set_done(&task.id, true, "", 2),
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
        doc.set_done(&done_first.id, true, "Eve", 7).unwrap();
        doc.set_done(&done_last.id, true, "Lucas", 8).unwrap();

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
        doc.set_done(&done.id, true, "Eve", 2).unwrap();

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
        phone.set_done(&task.id, true, "Eve", 3).unwrap();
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
        phone.set_done(&task.id, true, "Eve", 2).unwrap();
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
                "",
                Some(100),
                "  Travail  ",
                Some(90),
                1,
            )
            .unwrap();
        assert_eq!(task.group.as_deref(), Some("Travail"));
        assert_eq!(task.duration_min, Some(90));
        let reloaded = TasksDoc::load(&doc.save()).unwrap();
        assert_eq!(reloaded.get(&task.id).unwrap(), task);

        let edited = doc
            .update_planned(&task.id, "Rapport", "", Some(100), "Maison", None, 2)
            .unwrap();
        assert_eq!(edited.group.as_deref(), Some("Maison"));
        assert_eq!(edited.duration_min, None);
        // `update` ne touche ni au groupe ni à la durée ; groupe vide = aucun.
        let kept = doc.update(&task.id, "Rapport 2", "", None, 3).unwrap();
        assert_eq!(kept.group.as_deref(), Some("Maison"));
        let ungrouped = doc
            .update_planned(&task.id, "Rapport", "", None, " ", Some(5), 4)
            .unwrap();
        assert_eq!(ungrouped.group, None);
    }

    #[test]
    fn rejects_invalid_group_and_duration() {
        let mut doc = TasksDoc::new();
        let long = "g".repeat(MAX_GROUP + 1);
        assert!(matches!(
            doc.add_planned("Eve", "A", "", None, &long, None, 1),
            Err(Error::TaskGroupTooLong(_))
        ));
        for minutes in [0, MAX_DURATION_MIN + 1] {
            assert!(matches!(
                doc.add_planned("Eve", "A", "", None, "", Some(minutes), 1),
                Err(Error::TaskDurationInvalid(_))
            ));
        }
        assert!(doc
            .add_planned("Eve", "A", "", None, "", Some(MAX_DURATION_MIN), 1)
            .is_ok());
        assert!(doc.list().len() == 1);
    }

    #[test]
    fn groups_are_listed_once() {
        let mut doc = TasksDoc::new();
        doc.add_planned("Eve", "A", "", None, "Travail", None, 1)
            .unwrap();
        doc.add_planned("Eve", "B", "", None, "Travail", None, 2)
            .unwrap();
        doc.add_planned("Eve", "C", "", None, "courses", None, 3)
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
        pc.update_planned(&task.id, "Rapport", "", None, "Travail", Some(60), 2)
            .unwrap();
        phone.set_done(&task.id, true, "Eve", 3).unwrap();
        pc.merge(&mut phone).unwrap();
        phone.merge(&mut pc).unwrap();
        assert_eq!(pc.list(), phone.list());
        let merged = pc.get(&task.id).unwrap();
        assert!(merged.done);
        assert_eq!(merged.group.as_deref(), Some("Travail"));
        assert_eq!(merged.duration_min, Some(60));
    }
}
