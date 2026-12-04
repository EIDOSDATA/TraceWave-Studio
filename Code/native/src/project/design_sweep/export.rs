//! @brief 스윕의 원래 후보 순서·계산 재사용·결과 참조를 CSV로 교환한다.

use super::circuit_preview::{physical_model, planned_circuit_row};
use super::preview_input::CircuitSweepInput;
use super::storage::SavedDesignSweep;
use super::*;

const COLUMNS: [&str;21] = ["study_id","ordinal","base_revision_id","installation_scenario_id","definition_sha256",
    "candidate_record_sha256","evaluation_key","validation_status","state","outcome","first_equal_input_ordinal",
    "reused_from_ordinal","calculated_ordinal","calculated_snapshot_sha256","analysis_plan_sha256","job_attempts",
    "dataset_sha256","assessment_sha256","diagnostics_sha256","axis_values_si","diagnostic_codes"];

impl Project
{
    /// @brief 현재 기록된 한 시점의 후보 상태와 실제 계산 경로를 읽기 전용으로 기록한다.
    pub(crate) fn export_design_sweep(&self, id: Uuid) -> Result<Value>
    {
        let entry = self.design_sweep(id)?;
        let (definition,document) = self.design_sweep_baseline(id,entry)?;
        let circuit = &definition["network"]["circuit"];
        let spec = CircuitSweepInput::parse(&definition["specification"],&document,circuit)?;
        if spec.count != entry.count
        {
            return Err(Error::Integrity("봉인 연구의 후보 개수가 다릅니다."));
        }
        let model = physical_model(&document)?;
        let setup = crate::physical_setup::model(&document)?;
        let mut output = String::new();
        csv_row(&mut output,COLUMNS);
        let mut first_equal = BTreeMap::new();
        let study_id = id.to_string();
        for index in 0..entry.count
        {
            let row = match self.read_sweep_record(id,entry,index)?
            {
                Some(record) => record,
                None => planned_circuit_row(&spec,circuit,&document,&model,index)?.0,
            };
            let key = &row["evaluation_key"];
            let first = key.as_str().map_or(index,|key| *first_equal.entry(key.to_owned()).or_insert(index));
            let calculated = self.original_sweep_calculation(id,entry,index,&row)?;
            let attempts = calculated["attempts"].as_array().into_iter().flatten().map(|attempt| {
                json!({"phase":attempt["phase"],"job_id":attempt["job_id"]})
            }).collect::<Vec<_>>();
            let values = row["values"].as_array().into_iter().flatten().map(|value| {
                let (si,dimension) = if value["value"].is_object()
                {
                    (&value["value"]["value_si"],value["value"]["dimension"].clone())
                }
                else
                {
                    (&value["value"],json!("state"))
                };
                json!({"axis_id":value["id"],"kind":value["kind"],"index":value["index"],"value_si":si,"dimension":dimension})
            }).collect::<Vec<_>>();
            let codes = row["diagnostics"].as_array().into_iter().flatten().filter_map(|issue| issue["code"].as_str())
                .collect::<BTreeSet<_>>();
            let results = &row["results"];
            let record = entry.run.records.get(&index);
            let fields = [
                study_id.clone(),index.to_string(),cell(&document["revision_id"]),cell(&setup["active_scenario_id"]),
                cell(&entry.definition["sha256"]),record.map(|record| cell(&record.artifact["sha256"])).unwrap_or_default(),
                cell(key),cell(&row["validation_status"]),cell(&row["state"]),cell(&row["outcome"]),
                (first != index).then(|| first.to_string()).unwrap_or_default(),cell(&row["cached_from_ordinal"]),
                if results["dataset"].is_null() { String::new() } else { cell(&calculated["ordinal"]) },
                cell(&calculated["snapshot"]["artifact"]["sha256"]),cell(&calculated["analysis_plan"]["artifact"]["sha256"]),
                canonical_cell(&json!(attempts))?,cell(&results["dataset"]["sha256"]),cell(&results["assessment"]["sha256"]),
                cell(&results["diagnostics"]["sha256"]),canonical_cell(&json!(values))?,canonical_cell(&json!(codes))?,
            ];
            csv_row(&mut output,fields.iter().map(String::as_str));
            if output.len() > MAX_RESPONSE
            {
                return Err(Error::Resource("후보 CSV가 공개 응답 상한을 초과했습니다."));
            }
        }
        bounded(json!({"profile":DESIGN_SWEEP_PROFILE,"study_id":id,"row_count":entry.count,"csv":output}))
    }

    fn original_sweep_calculation(&self, id: Uuid, entry: &SavedDesignSweep, index: usize, row: &Value) -> Result<Value>
    {
        let mut current = row.clone();
        let mut ordinal = index;
        while let Some(previous) = current.get("cached_from_ordinal")
        {
            let previous = previous.as_u64().and_then(|value| usize::try_from(value).ok()).filter(|value| *value < ordinal)
                .ok_or(Error::Integrity("재사용 후보의 계산 기록이 순환하거나 순번이 다릅니다."))?;
            current = self.read_sweep_record(id,entry,previous)?
                .ok_or(Error::Integrity("재사용 후보의 원래 계산 기록이 없습니다."))?;
            if current["evaluation_key"] != row["evaluation_key"] || current["state"] != "completed"
            {
                return Err(Error::Integrity("재사용 후보의 계산 이유 또는 봉인 완료 상태가 다릅니다."));
            }
            ordinal = previous;
        }
        Ok(current)
    }
}

fn canonical_cell(value: &Value) -> Result<String>
{
    Ok(String::from_utf8(canonical_bytes(value)?).expect("정규 JSON의 UTF-8"))
}

fn cell(value: &Value) -> String
{
    value.as_str().map(str::to_owned).or_else(|| value.as_u64().map(|number| number.to_string())).unwrap_or_default()
}

fn csv_row<'a>(output: &mut String, values: impl IntoIterator<Item=&'a str>)
{
    for (index,value) in values.into_iter().enumerate()
    {
        if index > 0
        {
            output.push(',');
        }
        if value.contains([',','"','\r','\n'])
        {
            output.push('"');
            for character in value.chars()
            {
                if character == '"'
                {
                    output.push('"');
                }
                output.push(character);
            }
            output.push('"');
        }
        else
        {
            output.push_str(value);
        }
    }
    output.push_str("\r\n");
}
