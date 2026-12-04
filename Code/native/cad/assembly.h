/**
 * @file assembly.h
 * @brief 외부 STEP 파일을 공유 정의로 쓰는 XDE 작업 경계다.
 */
#pragma once

#include <filesystem>
#include <optional>
#include <stdexcept>
#include <string>
#include <TopoDS_Shape.hxx>
#include <TDF_Label.hxx>
#include <TDF_LabelSequence.hxx>
#include <TDocStd_Document.hxx>
#include <XCAFDoc_ShapeTool.hxx>
#include <STEPCAFControl_Reader.hxx>
#include <STEPCAFControl_Writer.hxx>
#include <TopLoc_Location.hxx>
#include <nlohmann/json_fwd.hpp>

/** @brief 재수신한 형상과 읽은 길이 단위 및 XDE 라벨이 속한 원본 문서를 보관한다. */
struct StoredStep
{
    TopoDS_Shape shape;
    std::string unit;
    std::optional<double> to_mm;
    Handle(TDocStd_Document) document;
    TDF_Label assembly;
};

class StoredStepError : public std::runtime_error
{
public:
    StoredStepError(const char* code, const char* message) : std::runtime_error(message), code(code)
    {
    }

    const char* code;
};

/** @brief 선언한 인스턴스를 AP242로 내보내고 같은 커널에서 계층을 재수신한다. */
void assemble_step(const std::filesystem::path& request, const std::filesystem::path& output);

/** @brief 봉인된 외부 STEP의 고체 또는 조립 트리를 확인한 길이 단위에서 mm로 변환한다. */
StoredStep read_stored_step(const std::filesystem::path& source);

/** @brief 원본 조립 노드의 경로, 공유 정의, 변환 및 배치된 B-rep 면의 기준점을 읽는다. */
nlohmann::json stored_step_datums(const StoredStep& step);

/** @brief 공유 정의와 인스턴스 계층을 유지하면서 새 CAD 문서에 배치한다. */
TDF_Label place_stored_tree(const StoredStep& stored, const TopLoc_Location& transform,
    const Handle(TDocStd_Document)& document, const std::string& id);

/** @brief 봉인 원본의 말단 배치와 교체를 새 조립에 적용하고 교차를 검사한다. */
StoredStep edit_stored_tree(const StoredStep& stored, const nlohmann::json& part, const TopLoc_Location& board,
    const std::filesystem::path& stage);

/** @brief 저장 조립 트리의 인스턴스 이름을 STEP 배치 관계에 기록한다. */
void export_stored_tree_names(const STEPCAFControl_Writer& writer, const TDF_LabelSequence& roots);

/** @brief STEP 배치 관계에서 저장 조립 인스턴스의 이름을 복원한다. */
void import_stored_tree_names(const STEPCAFControl_Reader& reader, const Handle(XCAFDoc_ShapeTool)& shapes);

/** @brief 새로 읽은 조립 트리의 정의 공유와 말단 배치가 원본과 같은지 확인한다. */
nlohmann::json check_stored_tree(const StoredStep& original, const TopLoc_Location& placement,
    const TDF_Label& restored, const std::string& id);
