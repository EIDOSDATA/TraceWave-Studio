/**
 * @file assembly.cpp
 * @brief 외부 STEP의 공유 정의를 유지한 중첩 조립체를 검증한다.
 */

#include "assembly.h"

#include <BRepAdaptor_Surface.hxx>
#include <BRepAlgoAPI_Common.hxx>
#include <BRepBndLib.hxx>
#include <BRepCheck_Analyzer.hxx>
#include <BRepGProp.hxx>
#include <BRep_Tool.hxx>
#include <Bnd_Box.hxx>
#include <GProp_GProps.hxx>
#include <Interface_Static.hxx>
#include <STEPCAFControl_Reader.hxx>
#include <STEPCAFControl_Writer.hxx>
#include <STEPConstruct_ExternRefs.hxx>
#include <STEPConstruct_Tool.hxx>
#include <STEPControl_Controller.hxx>
#include <StepBasic_ProductDefinitionRelationship.hxx>
#include <StepBasic_ConversionBasedUnitAndLengthUnit.hxx>
#include <StepBasic_LengthUnit.hxx>
#include <StepBasic_MeasureWithUnit.hxx>
#include <StepBasic_SiUnitAndLengthUnit.hxx>
#include <StepData_StepModel.hxx>
#include <StepGeom_GeometricRepresentationContextAndGlobalUnitAssignedContext.hxx>
#include <StepGeom_GeomRepContextAndGlobUnitAssCtxAndGlobUncertaintyAssCtx.hxx>
#include <StepRepr_GlobalUnitAssignedContext.hxx>
#include <StepRepr_NextAssemblyUsageOccurrence.hxx>
#include <StepRepr_ProductDefinitionShape.hxx>
#include <StepShape_ContextDependentShapeRepresentation.hxx>
#include <StepShape_ShapeRepresentation.hxx>
#include <TCollection_ExtendedString.hxx>
#include <TCollection_AsciiString.hxx>
#include <TCollection_HAsciiString.hxx>
#include <TDF_Tool.hxx>
#include <TDataStd_Name.hxx>
#include <TDocStd_Document.hxx>
#include <TopExp.hxx>
#include <TopExp_Explorer.hxx>
#include <TopoDS.hxx>
#include <TopTools_IndexedMapOfShape.hxx>
#include <TransferBRep.hxx>
#include <TransferBRep_ShapeMapper.hxx>
#include <Transfer_FinderProcess.hxx>
#include <XCAFApp_Application.hxx>
#include <XCAFDoc_DocumentTool.hxx>
#include <XCAFDoc_ShapeTool.hxx>
#include <XSControl_TransferWriter.hxx>
#include <XSControl_WorkSession.hxx>
#include <gp_Ax1.hxx>
#include <gp_Cylinder.hxx>
#include <gp_Pln.hxx>
#include <gp_Quaternion.hxx>
#include <gp_Trsf.hxx>
#include <nlohmann/json.hpp>

#include <array>
#include <algorithm>
#include <cctype>
#include <cmath>
#include <fstream>
#include <map>
#include <numbers>
#include <optional>
#include <set>
#include <stdexcept>
#include <string>
#include <vector>

namespace
{
using Json = nlohmann::json;
namespace fs = std::filesystem;
constexpr double tolerance_mm = 1e-6;

void check(bool condition, const char* message)
{
    if (!condition)
    {
        throw std::runtime_error(message);
    }
}

std::string name(const Json& value)
{
    const auto text = value.get<std::string>();
    check(!text.empty() && text.size() <= 256 && text.find('/') == std::string::npos
        && text.find('\0') == std::string::npos, "조립 이름의 길이나 경로 구분 문자가 유효하지 않습니다.");
    return text;
}

void assign_name(const TDF_Label& label, const std::string& text)
{
    TDataStd_Name::Set(label, TCollection_ExtendedString(text.c_str(), true));
}

std::string name(const TDF_Label& label)
{
    Handle(TDataStd_Name) attribute;
    check(label.FindAttribute(TDataStd_Name::GetID(), attribute), "재수신한 조립 이름이 없습니다.");
    const auto& text = attribute->Get();
    std::vector<char> buffer(static_cast<std::size_t>(text.LengthOfCString()) + 1);
    char* utf8 = buffer.data();
    text.ToUTF8CString(utf8);
    return buffer.data();
}

fs::path within(const fs::path& root, const std::string& uri)
{
    const auto relative = fs::path(std::u8string(uri.begin(), uri.end()));
    check(!relative.empty() && !relative.has_root_path(), "외부 STEP은 요청 기준의 상대 경로여야 합니다.");
    for (const auto& part : relative)
    {
        check(part != "." && part != "..", "외부 STEP에 상위 경로를 사용할 수 없습니다.");
    }
    const auto resolved = fs::canonical(root / relative);
    const auto inside = resolved.lexically_relative(root);
    check(!inside.empty() && !inside.has_root_path() && *inside.begin() != "..",
        "외부 STEP이 선언한 작업 폴더 밖에 있습니다.");
    check(fs::is_regular_file(resolved) && fs::file_size(resolved) <= 64 * 1024 * 1024,
        "외부 STEP 크기가 한도를 초과했습니다.");
    return resolved;
}

TopLoc_Location placement(const Json& value)
{
    auto xyz = value.get<std::array<double, 3>>();
    for (const double coordinate : xyz)
    {
        check(std::isfinite(coordinate) && std::abs(coordinate) <= 1e6, "유한한 mm 배치가 필요합니다.");
    }
    gp_Trsf transform;
    transform.SetTranslation(gp_Vec(xyz[0], xyz[1], xyz[2]));
    return TopLoc_Location(transform);
}

TDF_Label root_label(const Handle(XCAFDoc_ShapeTool)& tool)
{
    TDF_LabelSequence roots;
    tool->GetFreeShapes(roots);
    check(roots.Length() == 1, "STEP에 독립 최상위 정의 한 개가 필요합니다.");
    return roots.First();
}

void transfer_self_contained(STEPCAFControl_Reader& reader, const Handle(TDocStd_Document)& document)
{
    STEPConstruct_ExternRefs references(reader.Reader().WS());
    references.LoadExternRefs();
    check(references.NbExternRefs() == 0 && reader.Transfer(document), "자체 완결된 외부 STEP이 필요합니다.");
}

Handle(StepRepr_GlobalUnitAssignedContext) unit_context(const Handle(StepRepr_RepresentationContext)& context)
{
    const auto combined = Handle(StepGeom_GeomRepContextAndGlobUnitAssCtxAndGlobUncertaintyAssCtx)::DownCast(context);
    if (!combined.IsNull())
    {
        return combined->GlobalUnitAssignedContext();
    }
    const auto geometric = Handle(StepGeom_GeometricRepresentationContextAndGlobalUnitAssignedContext)::DownCast(context);
    return geometric.IsNull() ? Handle(StepRepr_GlobalUnitAssignedContext)::DownCast(context) : geometric->GlobalUnitAssignedContext();
}

double metric_scale(const Handle(StepBasic_NamedUnit)& unit)
{
    const auto metric = Handle(StepBasic_SiUnitAndLengthUnit)::DownCast(unit);
    if (metric.IsNull() || metric->Name() != StepBasic_sunMetre)
    {
        return 0.;
    }
    if (!metric->HasPrefix())
    {
        return 1000.;
    }
    if (metric->Prefix() == StepBasic_spMilli)
    {
        return 1.;
    }
    return metric->Prefix() == StepBasic_spCenti ? 10. : 0.;
}

double incoming_length(const Handle(StepBasic_NamedUnit)& unit)
{
    const auto inch = Handle(StepBasic_ConversionBasedUnitAndLengthUnit)::DownCast(unit);
    if (!inch.IsNull())
    {
        const auto definition = inch->ConversionFactor();
        std::string name = inch->Name().IsNull() ? "" : inch->Name()->ToCString();
        std::transform(name.begin(), name.end(), name.begin(), [](unsigned char ch) {return static_cast<char>(std::tolower(ch));});
        const double factor = definition.IsNull() ? 0. : metric_scale(definition->UnitComponent().NamedUnit()) * definition->ValueComponent();
        if (name != "inch" || !std::isfinite(factor) || std::abs(factor - 25.4) > 2.54e-9)
        {
            throw StoredStepError("E_UNIT", "외부 STEP의 인치 환산값이 25.4 mm와 다릅니다.");
        }
        return 25.4;
    }
    if (!Handle(StepBasic_SiUnitAndLengthUnit)::DownCast(unit).IsNull())
    {
        if (metric_scale(unit) == 1.)
        {
            return 1.;
        }
        throw StoredStepError("E_UNIT", "외부 STEP의 SI 길이는 mm여야 합니다.");
    }
    if (!Handle(StepBasic_LengthUnit)::DownCast(unit).IsNull())
    {
        throw StoredStepError("E_UNIT", "외부 STEP에 확인할 mm 또는 inch 길이 단위가 필요합니다.");
    }
    return 0.;
}

/** @brief 모든 형상 표현이 하나씩 참조하는 mm 또는 inch 단위와 실제 환산값을 확인한다. */
std::pair<std::string, std::optional<double>> step_units(const Handle(StepData_StepModel)& model)
{
    std::set<double> confirmed;
    for (int index = 1; index <= model->NbEntities(); ++index)
    {
        const auto representation = Handle(StepShape_ShapeRepresentation)::DownCast(model->Value(index));
        if (representation.IsNull())
        {
            continue;
        }
        const auto context = unit_context(representation->ContextOfItems());
        if (context.IsNull())
        {
            throw StoredStepError("E_UNIT", "외부 STEP 형상의 길이 단위 문맥이 없습니다.");
        }
        double scale = 0.;
        for (int item = 1; item <= context->NbUnits(); ++item)
        {
            const double candidate = incoming_length(context->UnitsValue(item));
            if (candidate == 0.)
            {
                continue;
            }
            if (scale != 0.)
            {
                throw StoredStepError("E_UNIT", "외부 STEP의 형상 표현마다 길이 단위는 한 개여야 합니다.");
            }
            scale = candidate;
        }
        if (scale == 0.)
        {
            throw StoredStepError("E_UNIT", "외부 STEP의 형상 표현에서 mm 또는 inch 단위를 찾을 수 없습니다.");
        }
        confirmed.insert(scale);
    }
    if (confirmed.empty())
    {
        throw StoredStepError("E_UNIT", "외부 STEP의 길이 단위를 읽을 수 없습니다.");
    }
    if (confirmed.size() > 1)
    {
        return {"mixed", std::nullopt};
    }
    const double scale = *confirmed.begin();
    return {scale == 1. ? "mm" : "inch", scale};
}

TDF_Label import_shape(const fs::path& path, const Handle(XCAFApp_Application)& application,
    const Handle(XCAFDoc_ShapeTool)& tool, const std::string& label)
{
    std::ifstream source(path, std::ios::binary);
    STEPCAFControl_Reader reader;
    Handle(TDocStd_Document) document;
    application->NewDocument("MDTV-XCAF", document);
    check(source.good() && reader.ReadStream("외부 STEP", source) == IFSelect_RetDone, "외부 STEP을 읽을 수 없습니다.");
    transfer_self_contained(reader, document);
    const auto root = root_label(XCAFDoc_DocumentTool::ShapeTool(document->Main()));
    check(!XCAFDoc_ShapeTool::IsAssembly(root), "가져오기는 단일 부품 정의를 지원합니다.");
    const auto result = tool->AddShape(XCAFDoc_ShapeTool::GetShape(root), false);
    assign_name(result, label);
    return result;
}

/** @brief XDE의 중첩 인스턴스 이름을 STEP 배치 관계에 기록한다. */
void write_occurrence_names(const STEPCAFControl_Writer& writer,
    const std::map<std::string, TDF_Label>& definitions)
{
    const auto& finder = writer.Writer().WS()->TransferWriter()->FinderProcess();
    std::set<const Standard_Transient*> named;
    for (const auto& [id, definition] : definitions)
    {
        TDF_LabelSequence components;
        XCAFDoc_ShapeTool::GetComponents(definition, components);
        for (int i = 1; i <= components.Length(); ++i)
        {
            const auto& instance = components.Value(i);
            const auto mapper = TransferBRep::ShapeMapper(finder, XCAFDoc_ShapeTool::GetShape(instance));
            Handle(StepShape_ContextDependentShapeRepresentation) representation;
            check(finder->FindTypedTransient(mapper,
                STANDARD_TYPE(StepShape_ContextDependentShapeRepresentation), representation),
                "중첩 인스턴스의 STEP 배치 관계를 찾을 수 없습니다.");
            const auto occurrence = representation->RepresentedProductRelation()->Definition()
                .ProductDefinitionRelationship();
            check(!occurrence.IsNull() && named.insert(occurrence.get()).second,
                "인스턴스와 STEP 배치 관계가 일대일로 대응하지 않습니다.");
            const Handle(TCollection_HAsciiString) label = new TCollection_HAsciiString(name(instance).c_str());
            occurrence->SetName(label);
        }
    }
}

/** @brief STEP의 배치 관계에 기록한 UTF-8 이름으로 재수신 인스턴스를 검증한다. */
void read_occurrence_names(const STEPCAFControl_Reader& reader, const Handle(XCAFDoc_ShapeTool)& shapes, bool require_names = true)
{
    const auto model = reader.Reader().StepModel();
    const STEPConstruct_Tool tool(reader.Reader().WS());
    std::set<std::string> labels;
    for (int i = 1; i <= model->NbEntities(); ++i)
    {
        const auto occurrence = Handle(StepRepr_NextAssemblyUsageOccurrence)::DownCast(model->Value(i));
        if (occurrence.IsNull())
        {
            continue;
        }
        const auto label = STEPCAFControl_Reader::FindInstance(occurrence, shapes, tool, reader.GetShapeLabelMap());
        check(!label.IsNull() && XCAFDoc_ShapeTool::IsComponent(label), "STEP 배치 관계에 해당하는 인스턴스가 없습니다.");
        TCollection_AsciiString entry;
        TDF_Tool::Entry(label, entry);
        check(labels.insert(entry.ToCString()).second, "읽은 STEP 배치 관계는 유일한 인스턴스에 대응해야 합니다.");
        if (!occurrence->Name().IsNull() && occurrence->Name()->Length() > 0)
        {
            assign_name(label, occurrence->Name()->ToCString());
        }
        else
        {
            check(!require_names, "읽은 STEP 배치 관계에 인스턴스 이름이 필요합니다.");
        }
    }
}

struct Leaf
{
    std::string definition;
    std::string label;
    std::array<double, 3> translation;
    std::array<double, 9> rotation;
    std::size_t solids;
    double volume;
};

struct StoredTreeBudget
{
    std::size_t nodes = 0;
};

using InstancePath = std::vector<int>;
using InstanceLocations = std::map<InstancePath, TopLoc_Location>;
using CopiedDefinitions = std::map<std::pair<std::string, InstancePath>, TDF_Label>;

struct LeafReplacement
{
    std::string digest;
    TopoDS_Shape shape;
    Json faces;
};

using LeafReplacements = std::map<InstancePath, LeafReplacement>;

struct StoredInstance
{
    TDF_Label occurrence;
    TDF_Label definition;
    InstancePath path;
    TopLoc_Location location;
    bool assembly;
};

/** @brief STEP의 원본 인덱스 경로와 정의 라벨을 부모 배치와 함께 수집한다. */
void read_instances(const TDF_Label& occurrence, InstancePath path, const TopLoc_Location& parent,
    std::vector<StoredInstance>& result)
{
    if (path.size() > 8 || result.size() >= 32)
    {
        throw StoredStepError("E_RESOURCE", "저장된 외부 STEP 조립은 경로 깊이 8과 노드 32개 이하여야 합니다.");
    }
    TDF_Label definition;
    if (!XCAFDoc_ShapeTool::GetReferredShape(occurrence, definition))
    {
        definition = occurrence;
    }
    const auto location = parent * XCAFDoc_ShapeTool::GetLocation(occurrence);
    const bool assembly = XCAFDoc_ShapeTool::IsAssembly(definition);
    const auto shape = XCAFDoc_ShapeTool::GetShape(definition);
    if (shape.IsNull() || (!assembly && shape.ShapeType() != TopAbs_SOLID))
    {
        throw StoredStepError("E_UNSUPPORTED", "STEP 조립의 말단은 닫힌 단일 고체여야 합니다.");
    }
    result.push_back({occurrence, definition, path, location, assembly});
    if (assembly)
    {
        TDF_LabelSequence components;
        XCAFDoc_ShapeTool::GetComponents(definition, components);
        check(!components.IsEmpty(), "외부 STEP 조립 안에 부품이 없습니다.");
        path.push_back(0);
        for (int index = 1; index <= components.Length(); ++index)
        {
            path.back() = index;
            read_instances(components.Value(index), path, location, result);
        }
    }
}

struct FaceDatum
{
    std::string kind;
    gp_Pnt point;
    gp_Dir direction;
};

/** @brief 실제 B-rep 평면의 외향 법선 또는 원통면의 해석축을 읽는다. */
std::optional<FaceDatum> face_datum(const TopoDS_Face& face)
{
    const BRepAdaptor_Surface surface(face);
    if (surface.GetType() == GeomAbs_Plane)
    {
        GProp_GProps properties;
        BRepGProp::SurfaceProperties(face, properties);
        auto direction = surface.Plane().Axis().Direction();
        if (face.Orientation() == TopAbs_REVERSED)
        {
            direction.Reverse();
        }
        return FaceDatum{"plane", properties.CentreOfMass(), direction};
    }
    if (surface.GetType() == GeomAbs_Cylinder)
    {
        const auto axis = surface.Cylinder().Axis();
        return FaceDatum{"axis", axis.Location(), axis.Direction()};
    }
    return std::nullopt;
}

/** @brief 원본 STEP과 같은 순서의 B-rep 면 번호, 평면 중심 및 원통 축을 읽는다. */
Json read_mate_faces(const TopoDS_Shape& shape)
{
    TopTools_IndexedMapOfShape faces;
    TopExp::MapShapes(shape, TopAbs_FACE, faces);
    Json result = Json::array();
    for (int index = 1; index <= faces.Extent(); ++index)
    {
        const auto datum = face_datum(TopoDS::Face(faces.FindKey(index)));
        if (datum)
        {
            const auto& point = datum->point;
            const auto& direction = datum->direction;
            result.push_back({{"index", index}, {"kind", datum->kind}, {"point_mm", {point.X(), point.Y(), point.Z()}},
                {"direction", {direction.X(), direction.Y(), direction.Z()}}});
        }
    }
    return result;
}

/** @brief 공유 정의를 따라 세계 변환을 누적하면서 각 말단의 형상과 이름을 기록한다. */
void inspect(const TDF_Label& label, const TopLoc_Location& location, const std::string& path,
    std::map<std::string, Leaf>& leaves, std::size_t depth, StoredTreeBudget* stored = nullptr)
{
    check(depth <= 16 && leaves.size() < 4096, "조립 깊이 또는 배치 수 상한입니다.");
    if (stored != nullptr && (depth >= 8 || ++stored->nodes > 32))
    {
        throw StoredStepError("E_UNSUPPORTED", "저장된 외부 STEP 조립은 깊이 8과 노드 32개 이하여야 합니다.");
    }
    TDF_LabelSequence components;
    if (XCAFDoc_ShapeTool::GetComponents(label, components))
    {
        for (int i = 1; i <= components.Length(); ++i)
        {
            const auto component = components.Value(i);
            TDF_Label definition;
            check(XCAFDoc_ShapeTool::GetReferredShape(component, definition), "조립 구성의 공유 정의를 찾을 수 없습니다.");
            inspect(definition, location * XCAFDoc_ShapeTool::GetLocation(component),
                path + "/" + name(component), leaves, depth + 1, stored);
        }
        return;
    }
    TCollection_AsciiString entry;
    TDF_Tool::Entry(label, entry);
    const auto translation = location.Transformation().TranslationPart();
    const auto transform = location.Transformation();
    std::array<double, 9> rotation;
    for (int index = 0; index < 9; ++index)
    {
        rotation[static_cast<std::size_t>(index)] = transform.Value(index / 3 + 1, index % 3 + 1);
    }
    const auto shape = XCAFDoc_ShapeTool::GetShape(label);
    std::size_t solids = 0;
    for (TopExp_Explorer explorer(shape, TopAbs_SOLID); explorer.More(); explorer.Next())
    {
        ++solids;
    }
    GProp_GProps properties;
    BRepGProp::VolumeProperties(shape, properties);
    check(solids > 0 && leaves.emplace(path, Leaf{name(label), entry.ToCString(),
        {translation.X(), translation.Y(), translation.Z()}, rotation, solids, std::abs(properties.Mass())}).second,
        "조립에 고체가 없거나 배치 경로가 중복되었습니다.");
}

Json compare(const std::map<std::string, Leaf>& original, const std::map<std::string, Leaf>& restored)
{
    check(!original.empty() && original.size() == restored.size(), "STEP의 공유 배치 수가 달라졌습니다.");
    std::map<std::string, std::string> definitions;
    std::set<std::string> matched;
    Json placements = Json::array();
    for (const auto& [path, before] : original)
    {
        const auto it = restored.find(path);
        if (it == restored.end())
        {
            std::string available;
            for (const auto& [candidate, leaf] : restored)
            {
                available += "\n" + candidate;
            }
            throw std::runtime_error("STEP 재수신의 인스턴스 경로가 다릅니다.\n" + path + available);
        }
        const auto& after = it->second;
        check(before.definition == after.definition && before.solids == after.solids
            && std::abs(before.volume - after.volume) <= std::max(1e-18, before.volume * 1e-7),
            "STEP 재수신의 공유 정의 이름·고체 수·부피가 다릅니다.");
        for (std::size_t i = 0; i < before.translation.size(); ++i)
        {
            check(std::abs(before.translation[i] - after.translation[i]) <= tolerance_mm, "STEP 재수신 배치가 다릅니다.");
        }
        for (std::size_t i = 0; i < before.rotation.size(); ++i)
        {
            check(std::abs(before.rotation[i] - after.rotation[i]) <= tolerance_mm, "STEP 재수신 회전이 다릅니다.");
        }
        const auto [entry, first] = definitions.emplace(before.label, after.label);
        check(first ? matched.insert(after.label).second : entry->second == after.label,
            "STEP 재수신에서 서로 다른 정의가 합쳐지거나 하나의 공유 정의가 분리됐습니다.");
        placements.push_back({{"path",path},{"definition",after.definition},{"translation_mm",after.translation},
            {"solid_count",after.solids},{"volume_mm3",after.volume}});
    }
    return {{"status","passed_same_kernel"},{"shared_definition_count",definitions.size()},
        {"placement_count",placements.size()},{"placements",placements}};
}

/** @brief 원본 정의마다 새 라벨을 하나 만들고 깊이 순서로 공유 인스턴스를 연결한다. */
TDF_Label copy_stored_definition(const TDF_Label& source, const Handle(XCAFDoc_ShapeTool)& tool,
    CopiedDefinitions& copied, const TopLoc_Location& offset, const InstanceLocations& changes,
    const LeafReplacements& replacements, InstancePath path = {1})
{
    TCollection_AsciiString identity;
    TDF_Tool::Entry(source, identity);
    const auto replacement = replacements.find(path);
    const auto descendant = [&](const auto& change) {
        return change.first.size() > path.size() && std::equal(path.begin(), path.end(), change.first.begin());
    };
    const bool changed = XCAFDoc_ShapeTool::IsAssembly(source)
        && (std::any_of(changes.begin(), changes.end(), descendant) || std::any_of(replacements.begin(), replacements.end(), descendant));
    const std::string definition_id = replacement == replacements.end()
        ? std::string(identity.ToCString()) : "replacement:" + replacement->second.digest;
    const auto key = std::make_pair(definition_id, changed ? path : InstancePath());
    if (const auto found = copied.find(key); found != copied.end())
    {
        return found->second;
    }
    const auto result = tool->NewShape();
    copied.emplace(key, result);
    TDF_LabelSequence components;
    if (XCAFDoc_ShapeTool::GetComponents(source, components))
    {
        path.push_back(0);
        for (int index = 1; index <= components.Length(); ++index)
        {
            path.back() = index;
            const auto component = components.Value(index);
            TDF_Label definition;
            check(XCAFDoc_ShapeTool::GetReferredShape(component, definition), "외부 조립의 공유 정의를 찾을 수 없습니다.");
            const auto child = copy_stored_definition(definition, tool, copied, TopLoc_Location(), changes, replacements, path);
            const auto edited = changes.find(path);
            const auto location = edited == changes.end() ? XCAFDoc_ShapeTool::GetLocation(component) : edited->second;
            const auto instance = tool->AddComponent(result, child, offset * location);
            check(!instance.IsNull(), "외부 조립의 배치 관계를 복제할 수 없습니다.");
            assign_name(instance, name(component));
        }
    }
    else
    {
        const auto shape = replacement == replacements.end() ? XCAFDoc_ShapeTool::GetShape(source) : replacement->second.shape;
        tool->SetShape(result, shape);
    }
    assign_name(result, name(source));
    return result;
}

/** @brief 조립 좌표의 X Y Z 순서 회전과 상대 이동 또는 기판 목표점의 이동을 계산한다. */
TopLoc_Location instance_delta(const Json& edit, const TopLoc_Location& original, const TopLoc_Location& board)
{
    const auto xyz = original.Transformation().TranslationPart();
    const gp_Pnt origin(xyz);
    const std::array<gp_Dir, 3> axes{gp_Dir(1., 0., 0.), gp_Dir(0., 1., 0.), gp_Dir(0., 0., 1.)};
    const auto angles = edit.value("rotation_deg", std::array<double, 3>{});
    gp_Trsf delta;
    for (std::size_t axis = 0; axis < axes.size(); ++axis)
    {
        check(std::isfinite(angles[axis]) && std::abs(angles[axis]) <= 360., "외부 STEP 말단의 회전 범위가 다릅니다.");
        const double angle = std::remainder(angles[axis], 360.);
        if (angle != 0.)
        {
            gp_Trsf turn;
            turn.SetRotation(gp_Ax1(origin, axes[axis]), angle * std::numbers::pi_v<double> / 180.);
            delta.PreMultiply(turn);
        }
    }
    const bool target = edit.contains("target_origin_mm");
    const auto position = edit.at(target ? "target_origin_mm" : "translation_mm").get<std::array<double, 3>>();
    check(std::all_of(position.begin(), position.end(), [](double value) {return std::isfinite(value) && std::abs(value) <= 1e6;}),
        "외부 STEP 말단 배치 좌표가 유한한 범위를 벗어났습니다.");
    const gp_Pnt requested(position[0], position[1], position[2]);
    const gp_Vec shift = target ? gp_Vec(origin, requested.Transformed(board.Transformation().Inverted())) : gp_Vec(requested.XYZ());
    delta.SetTranslationPart(gp_Vec(delta.TranslationPart()) + shift);
    return TopLoc_Location(delta);
}

/** @brief 실제 이동한 말단과 다른 말단이 체적으로 겹치는지 검사한다. */
void check_stored_intersections(const std::vector<StoredInstance>& instances, const InstanceLocations& modified,
    const LeafReplacements& replacements)
{
    struct PlacedLeaf
    {
        TopoDS_Shape shape;
        std::array<double, 6> bounds;
        bool moved;
    };
    std::vector<PlacedLeaf> placed;
    for (const auto& node : instances)
    {
        if (node.assembly)
        {
            continue;
        }
        const auto change = modified.find(node.path);
        const auto location = change != modified.end() ? change->second * node.location : node.location;
        const auto replacement = replacements.find(node.path);
        const auto definition = replacement == replacements.end() ? XCAFDoc_ShapeTool::GetShape(node.definition) : replacement->second.shape;
        const auto shape = definition.Moved(location);
        Bnd_Box box;
        BRepBndLib::AddOptimal(shape, box, false, false);
        std::array<double, 6> bounds;
        box.Get(bounds[0], bounds[1], bounds[2], bounds[3], bounds[4], bounds[5]);
        placed.push_back({shape, bounds, change != modified.end() || replacement != replacements.end()});
    }
    for (std::size_t current = 0; current < placed.size(); ++current)
    {
        for (std::size_t other = 0; other < current; ++other)
        {
            const auto& a = placed[current];
            const auto& b = placed[other];
            if (!a.moved && !b.moved)
            {
                continue;
            }
            const auto gap = [&](std::size_t axis) {
                return std::min(a.bounds[axis+3], b.bounds[axis+3]) - std::max(a.bounds[axis], b.bounds[axis]);
            };
            if (gap(0) <= tolerance_mm || gap(1) <= tolerance_mm || gap(2) <= tolerance_mm)
            {
                continue;
            }
            BRepAlgoAPI_Common overlap(a.shape, b.shape);
            check(overlap.IsDone(), "STEP 말단 사이의 교차를 검사할 수 없습니다.");
            GProp_GProps volume;
            BRepGProp::VolumeProperties(overlap.Shape(), volume);
            check(std::abs(volume.Mass()) <= tolerance_mm * tolerance_mm * tolerance_mm,
                "배치한 STEP 말단 부품끼리 체적이 겹칩니다.");
        }
    }
}

/** @brief 원본과 공여 고체의 실제 평면 또는 원통 축이 명시 면 번호에서 같은지 확인한다. */
void check_replaced_faces(const TopoDS_Shape& original, const TopoDS_Shape& replacement, const Json& pairs)
{
    if (pairs.empty())
    {
        return;
    }
    const auto before = read_mate_faces(original);
    const auto after = read_mate_faces(replacement);
    for (const auto& pair : pairs)
    {
        const auto from = std::find_if(before.begin(), before.end(), [&](const Json& face) {return face["index"] == pair.at(0);});
        const auto to = std::find_if(after.begin(), after.end(), [&](const Json& face) {return face["index"] == pair.at(1);});
        check(from != before.end() && to != after.end() && (*from)["kind"] == (*to)["kind"],
            "원본과 교체 부품의 지정 면에 같은 평면 또는 원통축이 필요합니다.");
    }
}

/** @brief 원본 좌표에서 배치된 고체의 면을 읽고 교체 고체에는 명시한 대응 번호를 적용한다. */
FaceDatum instance_face(const StoredInstance& node, int index, const std::string& kind, const LeafReplacements& replacements)
{
    auto shape = XCAFDoc_ShapeTool::GetShape(node.definition);
    if (const auto replacement = replacements.find(node.path); replacement != replacements.end())
    {
        const auto& faces = replacement->second.faces;
        const auto pair = std::find_if(faces.begin(), faces.end(), [&](const Json& pair) {return pair.at(0) == index;});
        check(pair != faces.end(), "STEP 맞춤이 쓰는 원본 면을 교체 고체의 면에 대응해야 합니다.");
        index = pair->at(1).get<int>();
        shape = replacement->second.shape;
    }
    TopTools_IndexedMapOfShape faces;
    TopExp::MapShapes(shape.Moved(node.location), TopAbs_FACE, faces);
    check(index >= 1 && index <= faces.Extent(), "STEP 맞춤을 위한 원본 면 번호를 찾을 수 없습니다.");
    const auto datum = face_datum(TopoDS::Face(faces.FindKey(index)));
    check(datum.has_value() && datum->kind == kind, "STEP 맞춤에 지정한 같은 종류의 평면 또는 원통축이 필요합니다.");
    return *datum;
}

/** @brief 상대 부품의 최종 면을 따라 최소 회전과 필요한 평면·축 간격 보정을 계산한다. */
TopLoc_Location mate_delta(const Json& request, const StoredInstance& source, const StoredInstance& target,
    const TopLoc_Location& target_delta, const LeafReplacements& replacements)
{
    const auto kind = request.at("kind").get<std::string>();
    const auto origin = instance_face(source, request.at("face").get<int>(), kind, replacements);
    auto reference = instance_face(target, request.at("target_face").get<int>(), kind, replacements);
    reference.point.Transform(target_delta.Transformation());
    reference.direction.Transform(target_delta.Transformation());
    if (request.at("sense") == "opposed")
    {
        reference.direction.Reverse();
    }
    else
    {
        check(request.at("sense") == "same", "STEP 맞춤 방향은 같음 또는 반대여야 합니다.");
    }
    gp_Trsf correction;
    correction.SetRotation(gp_Quaternion(gp_Vec(origin.direction), gp_Vec(reference.direction)));
    const gp_Vec separation(origin.point, reference.point);
    const gp_Vec direction(reference.direction);
    const auto along = direction.Multiplied(separation.Dot(direction));
    const auto adjustment = kind == "plane" ? along : separation.Subtracted(along);
    correction.SetTranslationPart(gp_Vec(origin.point.Transformed(correction), origin.point).Added(adjustment));
    return TopLoc_Location(correction);
}
}

void assemble_step(const std::filesystem::path& request, const std::filesystem::path& output)
{
    check(fs::file_size(request) <= 1024 * 1024 && fs::is_directory(output) && fs::is_empty(output),
        "조립 요청 크기 또는 빈 출력 폴더 조건이 다릅니다.");
    std::ifstream stream(request, std::ios::binary);
    const auto input = Json::parse(stream);
    check(input.at("schema") == "tracewave.cad-assembly/0.1", "지원하지 않는 조립 요청 형식입니다.");
    const auto base = fs::canonical(request).parent_path();
    auto application = XCAFApp_Application::GetApplication();
    Handle(TDocStd_Document) document;
    application->NewDocument("MDTV-XCAF", document);
    const auto shapes = XCAFDoc_DocumentTool::ShapeTool(document->Main());
    std::map<std::string, TDF_Label> definitions;
    const auto& parts = input.at("parts");
    const auto& groups = input.at("assemblies");
    check(parts.is_array() && groups.is_array() && !parts.empty() && !groups.empty()
        && parts.size() + groups.size() <= 128, "조립 정의 수가 상한을 초과했습니다.");
    for (const auto& part : parts)
    {
        const auto id = name(part.at("id"));
        check(!definitions.contains(id), "중복한 부품 정의입니다.");
        definitions.emplace(id, import_shape(within(base, part.at("uri").get<std::string>()),
            application, shapes, name(part.at("name"))));
    }
    for (const auto& group : groups)
    {
        const auto id = name(group.at("id"));
        check(!definitions.contains(id), "중복한 조립 정의입니다.");
        const auto container = shapes->NewShape();
        assign_name(container, name(group.at("name")));
        const auto& components = group.at("components");
        check(components.is_array() && !components.empty() && components.size() <= 128,
            "유효한 조립 구성 목록이 필요합니다.");
        std::set<std::string> siblings;
        for (const auto& component : components)
        {
            const auto child = name(component.at("name"));
            const auto target = definitions.find(name(component.at("definition_id")));
            check(target != definitions.end() && siblings.insert(child).second, "조립 구성에 이전 정의와 고유한 이름이 필요합니다.");
            const auto instance = shapes->AddComponent(container, target->second, placement(component.at("translation_mm")));
            check(!instance.IsNull(), "공유 인스턴스 배치가 실패했습니다.");
            assign_name(instance, child);
        }
        definitions.emplace(id, container);
    }
    shapes->UpdateAssemblies();
    const auto root = root_label(shapes);
    check(definitions.at(name(input.at("root_id"))) == root, "선언한 최상위 조립과 실제 정의가 다릅니다.");
    std::map<std::string, Leaf> expected;
    inspect(root, TopLoc_Location(), name(root), expected, 0);

    STEPControl_Controller::Init();
    check(Interface_Static::SetCVal("write.step.schema", "AP242DIS")
        && Interface_Static::SetCVal("write.step.unit", "MM"), "AP242 또는 mm 설정이 실패했습니다.");
    STEPCAFControl_Writer writer;
    writer.SetNameMode(true);
    check(writer.Transfer(document, STEPControl_AsIs), "공유 조립의 STEP 변환이 실패했습니다.");
    write_occurrence_names(writer, definitions);
    const auto step = output / "assembly.step";
    std::ofstream destination(step, std::ios::binary);
    check(writer.WriteStream(destination) == IFSelect_RetDone, "조립 STEP 저장이 실패했습니다.");
    destination.close();
    check(destination.good(), "조립 STEP 파일을 닫을 수 없습니다.");
    std::ifstream exported(step, std::ios::binary);
    STEPCAFControl_Reader reader;
    reader.SetNameMode(true);
    Handle(TDocStd_Document) restored;
    application->NewDocument("MDTV-XCAF", restored);
    check(reader.ReadStream("TraceWave assembly", exported) == IFSelect_RetDone
        && reader.Transfer(restored), "조립 STEP 재수신이 실패했습니다.");
    const auto restored_shapes = XCAFDoc_DocumentTool::ShapeTool(restored->Main());
    read_occurrence_names(reader, restored_shapes);
    const auto restored_root = root_label(restored_shapes);
    std::map<std::string, Leaf> actual;
    inspect(restored_root, TopLoc_Location(), name(restored_root), actual, 0);
    std::ofstream verification(output / "assembly-validation.json", std::ios::binary);
    verification << compare(expected, actual).dump();
    verification.close();
    check(verification.good(), "조립 검증 파일 저장이 실패했습니다.");
}

StoredStep read_stored_step(const std::filesystem::path& source)
{
    check(fs::is_regular_file(source) && fs::file_size(source) <= 48 * 1024, "봉인된 외부 STEP 작업 파일을 확인할 수 없습니다.");
    std::ifstream file(source, std::ios::binary);
    STEPCAFControl_Reader reader;
    reader.SetNameMode(true);
    check(file.good() && reader.ReadStream("TraceWave stored STEP", file) == IFSelect_RetDone, "봉인된 외부 STEP을 읽을 수 없습니다.");
    auto& core = reader.ChangeReader();
    const auto [unit, scale] = step_units(core.StepModel());
    core.SetSystemLengthUnit(1.);
    if (core.NbRootsForTransfer() != 1)
    {
        throw StoredStepError("E_UNSUPPORTED", "저장된 외부 STEP에 단일 루트가 필요합니다.");
    }
    Handle(TDocStd_Document) document;
    XCAFApp_Application::GetApplication()->NewDocument("MDTV-XCAF", document);
    transfer_self_contained(reader, document);
    const auto shapes = XCAFDoc_DocumentTool::ShapeTool(document->Main());
    const auto root = root_label(shapes);
    const auto shape = XCAFDoc_ShapeTool::GetShape(root);
    TDF_Label definition = root;
    XCAFDoc_ShapeTool::GetReferredShape(root, definition);
    if (definition.IsNull())
    {
        definition = root;
    }
    const bool assembly = XCAFDoc_ShapeTool::IsAssembly(definition);
    if (shape.IsNull() || (shape.ShapeType() != TopAbs_SOLID && !assembly))
    {
        throw StoredStepError("E_UNSUPPORTED", "저장된 외부 STEP은 닫힌 고체 또는 공유 조립체여야 합니다.");
    }
    check(BRepCheck_Analyzer(shape).IsValid(), "외부 STEP의 고체 위상이 유효하지 않습니다.");
    int faces = 0;
    for (TopExp_Explorer face(shape, TopAbs_FACE); face.More(); face.Next())
    {
        if (++faces > 256)
        {
            throw StoredStepError("E_RESOURCE", "외부 STEP의 면 수가 상한을 초과했습니다.");
        }
    }
    for (TopExp_Explorer shell(shape, TopAbs_SHELL); shell.More(); shell.Next())
    {
        check(BRep_Tool::IsClosed(shell.Current()), "외부 STEP의 고체 외피가 닫히지 않았습니다.");
    }
    std::size_t solids = 0;
    for (TopExp_Explorer solid(shape, TopAbs_SOLID); solid.More(); solid.Next())
    {
        GProp_GProps mass;
        BRepGProp::VolumeProperties(solid.Current(), mass);
        check(std::isfinite(mass.Mass()) && mass.Mass() > 0., "외부 STEP 고체의 부피가 양수여야 합니다.");
        ++solids;
    }
    if (assembly)
    {
        read_occurrence_names(reader, shapes, false);
        std::vector<StoredInstance> instances;
        read_instances(root, {1}, TopLoc_Location(), instances);
        const auto leaves = std::count_if(instances.begin(), instances.end(), [](const StoredInstance& node) {return !node.assembly;});
        if (leaves < 1 || leaves > 16 || static_cast<std::size_t>(leaves) != solids)
        {
            throw StoredStepError("E_UNSUPPORTED", "외부 STEP 조립체에는 닫힌 말단 고체 1~16개가 필요합니다.");
        }
    }
    return {shape, unit, scale, document, assembly ? root : TDF_Label()};
}

Json stored_step_datums(const StoredStep& step)
{
    Json tree = Json::array();
    Json faces = Json::array();
    if (step.assembly.IsNull())
    {
        faces.push_back({{"path", {1}}, {"faces", read_mate_faces(step.shape)}});
    }
    else
    {
        std::vector<StoredInstance> instances;
        read_instances(step.assembly, {1}, TopLoc_Location(), instances);
        for (const auto& node : instances)
        {
            TCollection_AsciiString identity;
            TDF_Tool::Entry(node.definition, identity);
            const auto transform = node.location.Transformation();
            Json matrix = Json::array();
            for (int axis = 1; axis <= 3; ++axis)
            {
                matrix.push_back({transform.Value(axis, 1), transform.Value(axis, 2), transform.Value(axis, 3), transform.Value(axis, 4)});
            }
            tree.push_back({{"path", node.path}, {"name", name(node.occurrence)}, {"definition_name", name(node.definition)},
                {"definition", identity.ToCString()}, {"assembly", node.assembly}, {"transform_mm", std::move(matrix)}});
            if (!node.assembly)
            {
                const auto shape = XCAFDoc_ShapeTool::GetShape(node.definition).Moved(node.location);
                faces.push_back({{"path", node.path}, {"faces", read_mate_faces(shape)}});
            }
        }
    }
    return {{"assembly_instances", std::move(tree)}, {"mate_faces", std::move(faces)}};
}

TDF_Label place_stored_tree(const StoredStep& stored, const TopLoc_Location& transform,
    const Handle(TDocStd_Document)& document, const std::string& id)
{
    auto source = stored.assembly;
    TDF_Label referred;
    if (XCAFDoc_ShapeTool::GetReferredShape(source, referred))
    {
        source = referred;
    }
    const auto tool = XCAFDoc_DocumentTool::ShapeTool(document->Main());
    const auto world = transform * XCAFDoc_ShapeTool::GetLocation(stored.assembly);
    CopiedDefinitions copied;
    const auto root = copy_stored_definition(source, tool, copied, world, {}, {});
    assign_name(root, id);
    tool->UpdateAssemblies();
    return root;
}

StoredStep edit_stored_tree(const StoredStep& stored, const Json& part, const TopLoc_Location& board, const fs::path& stage)
{
    const auto offsets = part.value("instance_offsets", Json::array());
    const auto changes = part.value("instance_replacements", Json::array());
    check(!stored.assembly.IsNull() && offsets.is_array() && offsets.size() <= 16
        && changes.is_array() && changes.size() <= 16 && !(changes.empty() && offsets.empty()),
        "말단 배치를 적용할 공유 STEP 조립과 원본 경로가 필요합니다.");
    std::vector<StoredInstance> source;
    read_instances(stored.assembly, {1}, TopLoc_Location(), source);
    const auto leaf = [&](const InstancePath& path) -> const StoredInstance& {
        const auto node = std::find_if(source.begin(), source.end(), [&](const StoredInstance& node) {
            return !node.assembly && node.path == path;
        });
        check(node != source.end(), "원본 STEP에서 편집할 말단 경로를 찾을 수 없습니다.");
        return *node;
    };
    const auto sources = part.value("replacement_sources", Json::array());
    std::map<std::string, TopoDS_Shape> shapes;
    LeafReplacements replacements;
    for (const auto& change : changes)
    {
        const auto path = change.at("path").get<InstancePath>();
        const auto& node = leaf(path);
        const auto digest = change.at("source_sha256").get<std::string>();
        const auto material = std::find_if(sources.begin(), sources.end(), [&](const Json& source) {
            return source.at("id") == change.at("source_part_id") && source.at("source_step").at("sha256") == digest;
        });
        check(material != sources.end(), "STEP 조립 교체 원본의 ID와 해시 연결이 다릅니다.");
        auto found = shapes.find(digest);
        if (found == shapes.end())
        {
            const auto id = material->at("id").get<std::string>();
            check(id.size() == 36 && id.find_first_not_of("0123456789abcdef-") == std::string::npos,
                "STEP 교체 원본에는 정규 UUID가 필요합니다.");
            const auto filename = stage / "external" / (id + ".step");
            check(fs::file_size(filename) == material->at("source_step").at("bytes").get<std::uintmax_t>(),
                "STEP 교체 원본의 작업 바이트 수가 다릅니다.");
            const auto donor = read_stored_step(filename);
            check(donor.assembly.IsNull(), "STEP 조립 말단을 교체할 원본은 단일 고체여야 합니다.");
            found = shapes.emplace(digest, donor.shape).first;
        }
        check_replaced_faces(XCAFDoc_ShapeTool::GetShape(node.definition), found->second, change.at("faces"));
        check(replacements.emplace(path, LeafReplacement{digest, found->second, change.at("faces")}).second,
            "같은 STEP 말단을 두 교체 원본으로 바꿀 수 없습니다.");
    }
    std::map<InstancePath, const Json*> directives;
    for (const auto& record : offsets)
    {
        check(directives.emplace(record.at("path").get<InstancePath>(), &record).second,
            "같은 원본 STEP 말단을 중복 배치할 수 없습니다.");
    }
    InstanceLocations deltas;
    std::set<InstancePath> visiting;
    const auto solve = [&](const auto& recurse, const InstancePath& path) -> TopLoc_Location {
        if (const auto solved = deltas.find(path); solved != deltas.end())
        {
            return solved->second;
        }
        const auto selected = directives.find(path);
        if (selected == directives.end())
        {
            return {};
        }
        check(visiting.insert(path).second, "순환 참조가 있는 STEP 맞춤은 실행할 수 없습니다.");
        const auto& node = leaf(path);
        const auto& record = *selected->second;
        TopLoc_Location delta;
        if (const auto mate = record.find("mate"); mate != record.end())
        {
            const auto target = mate->at("target_path").get<InstancePath>();
            delta = mate_delta(*mate, node, leaf(target), recurse(recurse, target), replacements);
        }
        else
        {
            delta = instance_delta(record, node.location, board);
        }
        visiting.erase(path);
        deltas.emplace(path, delta);
        return delta;
    };
    InstanceLocations local;
    for (const auto& directive : directives)
    {
        const auto& path = directive.first;
        const auto& node = leaf(path);
        const auto delta = solve(solve, path);
        const auto parent = node.location * XCAFDoc_ShapeTool::GetLocation(node.occurrence).Inverted();
        local.emplace(path, parent.Inverted() * delta * node.location);
    }
    check_stored_intersections(source, deltas, replacements);
    Handle(TDocStd_Document) document;
    XCAFApp_Application::GetApplication()->NewDocument("MDTV-XCAF", document);
    const auto tool = XCAFDoc_DocumentTool::ShapeTool(document->Main());
    CopiedDefinitions copied;
    const auto root = copy_stored_definition(source.front().definition, tool, copied, source.front().location, local, replacements);
    tool->UpdateAssemblies();
    const auto shape = XCAFDoc_ShapeTool::GetShape(root);
    check(!shape.IsNull() && BRepCheck_Analyzer(shape).IsValid(), "배치한 STEP 조립의 형상이 유효하지 않습니다.");
    int faces = 0;
    for (TopExp_Explorer face(shape, TopAbs_FACE); face.More(); face.Next())
    {
        if (++faces > 256)
        {
            throw StoredStepError("E_RESOURCE", "편집한 외부 STEP 조립의 면 수가 상한을 초과했습니다.");
        }
    }
    return {shape, stored.unit, stored.to_mm, document, root};
}

void export_stored_tree_names(const STEPCAFControl_Writer& writer, const TDF_LabelSequence& roots)
{
    std::map<std::string,TDF_Label> definitions;
    TDF_LabelSequence pending = roots;
    while (pending.Length() > 0)
    {
        const auto label = pending.First();
        pending.Remove(1);
        TCollection_AsciiString identity;
        TDF_Tool::Entry(label, identity);
        if (!definitions.emplace(identity.ToCString(),label).second)
        {
            continue;
        }
        TDF_LabelSequence components;
        XCAFDoc_ShapeTool::GetComponents(label, components);
        for (int index = 1; index <= components.Length(); ++index)
        {
            TDF_Label definition;
            check(XCAFDoc_ShapeTool::GetReferredShape(components.Value(index), definition), "출력 조립의 공유 정의를 찾을 수 없습니다.");
            pending.Append(definition);
        }
    }
    write_occurrence_names(writer, definitions);
}

void import_stored_tree_names(const STEPCAFControl_Reader& reader, const Handle(XCAFDoc_ShapeTool)& shapes)
{
    read_occurrence_names(reader, shapes);
}

Json check_stored_tree(const StoredStep& original, const TopLoc_Location& placement,
    const TDF_Label& restored, const std::string& id)
{
    TDF_Label source = original.assembly;
    TDF_Label definition;
    if (XCAFDoc_ShapeTool::GetReferredShape(source, definition))
    {
        source = definition;
    }
    std::map<std::string, Leaf> expected;
    std::map<std::string, Leaf> received;
    TDF_Label received_definition;
    if (!XCAFDoc_ShapeTool::GetReferredShape(restored, received_definition))
    {
        received_definition = restored;
    }
    StoredTreeBudget original_budget;
    StoredTreeBudget restored_budget;
    inspect(source, placement * XCAFDoc_ShapeTool::GetLocation(original.assembly), id, expected, 0, &original_budget);
    inspect(received_definition, XCAFDoc_ShapeTool::GetLocation(restored), id, received, 0, &restored_budget);
    auto verified = compare(expected, received);
    verified["original_root_name"] = name(source);
    return verified;
}
